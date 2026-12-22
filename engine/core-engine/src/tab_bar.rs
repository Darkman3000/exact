//! Native root tab bar projection (`LLP 1059`, `LLP 1212`).
//!
//! Projects a horizontal root `role="tablist"` (without `appearance="none"`) inside a
//! tabbed `routes` application onto `Table::TabBar`, `Table::TabBarItem`, and optional
//! `Table::TabBarAccessory` rows when every visible child is a `role="tab"` carrying the
//! `LLP 1059` tab-bar shape (icon + label), preserving text-only `role="tablist"`
//! fixtures, mixed/non-tab bars, vertical rails, and `appearance="none"` hand-drawn tab
//! bars unchanged.

use super::publication::{insert, side, Sites};
use exact_core::{
    scene_delta::{columns::Value, ReaderProjection, StringProperty, TextNode},
    scene_names::NodeNumbers,
    style_ir::Display,
};
use exact_scene::{Covered, TabBar, TabBarAccessory, TabBarItem, Tables};
use exact_schema::PropId;
use std::collections::{BTreeMap, BTreeSet};

impl<const SELECT: u32> Sites<SELECT> {
    pub(super) fn publish_tab_bars(
        &self,
        reader: &ReaderProjection,
        numbers: &NodeNumbers,
        tables: &mut Tables,
    ) {
        publish(&self.plan, reader, numbers, tables, !self.drawn_bars);
    }
}

impl crate::native::Navigation {
    /// True when a structural delta cannot alter `chrome`, `chrome_items`, `covered`,
    /// `tab_bars`, or navigation coverage, allowing direct delta publication without cloning
    /// the whole projection.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn unchanged(
        &self,
        removed: &[(usize, u32, u64)],
        rebuilt: &[u32],
        nav_updates: &[(u32, crate::native::NavUpdate)],
        presentation: &crate::routing::PresentedNavigation,
        has_tab_routes: bool,
        sides: &exact_scene::Sides,
        scene: &exact_scene::Snapshot,
    ) -> bool {
        let watched = |name: Option<&str>| name.is_some_and(|n| self.watched_names.contains(n));
        if self.last_presentation != *presentation
            || removed.iter().any(|&(_, node, _)| {
                self.routes.contains_key(&node)
                    || watched(self.nodes.get(&node).and_then(|n| n.props.name.as_deref()))
            })
            || nav_updates.iter().any(|(node, update)| {
                update.route.is_some()
                    || self.routes.contains_key(node)
                    || self.nodes.get(node).map_or_else(
                        || watched(update.props.name.as_deref()),
                        |old| old.props != update.props,
                    )
            })
        {
            return false;
        }
        rebuilt
            .iter()
            .all(|&node| !self.touches_chrome(node, has_tab_routes, sides, scene))
    }

    pub(super) fn touches_chrome(
        &self,
        node: u32,
        has_tab_routes: bool,
        sides: &exact_scene::Sides,
        scene: &exact_scene::Snapshot,
    ) -> bool {
        let ancestor_of =
            |tip: u32| core::iter::successors(Some(tip), |&n| scene.parent(n)).any(|n| n == node);
        if self.routes.keys().any(|&r| ancestor_of(r))
            || sides
                .chrome
                .values()
                .any(|(c, _)| c.back != 0 && ancestor_of(c.back))
        {
            return true;
        }
        let (mut cur, mut in_entry) = (node, false);
        loop {
            if self
                .nodes
                .get(&cur)
                .is_some_and(|n| n.props.facts & exact_schema::bars::fact::HEADER != 0)
                || sides.covered.contains_key(&u64::from(cur))
                || sides.chrome_items.contains_key(&u64::from(cur))
            {
                return true;
            }
            if has_tab_routes && cur != node {
                in_entry |= sides.entries.values().any(|(e, _)| e.node == cur);
            }
            let Some(p) = scene.parent(cur) else {
                return has_tab_routes && !in_entry;
            };
            cur = p;
        }
    }
}

/// Publish `Table::TabBar`, `Table::TabBarItem`, `Table::TabBarAccessory`, and `Table::Covered`
/// for a qualifying horizontal root `role="tablist"` in a tabbed router plan.
fn publish(
    plan: &exact_plan::Plan,
    reader: &ReaderProjection,
    numbers: &NodeNumbers,
    tables: &mut Tables,
    emit_covered: bool,
) {
    tables.sides.tab_bars.clear();
    tables.sides.tab_bar_items.clear();
    tables.sides.tab_bar_accessories.clear();

    // Only project native tab bar chrome for plans declaring >= 2 `tab` routes (`LLP 1212`).
    if plan.routes.iter().filter(|r| r.tab).nth(1).is_none() {
        return;
    }

    let entries = || tables.sides.entries.values().map(|(e, _)| e);
    let Some(primary_outlet) = entries()
        .filter(|e| e.modal_group == 0 && e.outlet != 0)
        .min_by_key(|e| e.presented_stack == 0)
        .map(|e| e.outlet)
    else {
        return;
    };
    let tree = TabTree {
        reader,
        numbers,
        tables,
        routes: entries().map(|e| e.node).collect(),
        items: tables
            .items
            .iter()
            .map(|item| (item.node.node, item))
            .collect(),
    };

    // Walk root subtrees outside route content tracking ancestor `display: none` so a
    // `display: none` wrapper marks the projected tab bar hidden.
    let mut stack: Vec<(u32, Option<u32>, bool)> = tables
        .roots
        .iter()
        .rev()
        .map(|&r| (r, None, false))
        .collect();
    let (tablist_node, tablist_parent, tablist_ancestor_hidden, hidden, tabs, minimize) = loop {
        let Some((node_id, parent_id, ancestor_hidden)) = stack.pop() else {
            return;
        };
        if tree.routes.contains(&node_id) {
            continue;
        }
        let Some(item) = tree.items.get(&node_id) else {
            continue;
        };
        let Some(row) = tree.row(node_id) else {
            continue;
        };
        let hidden = ancestor_hidden || is_hidden(&row);
        if !role(&row, "tablist") {
            stack.extend(
                item.children
                    .iter()
                    .rev()
                    .map(|&id| (id, Some(node_id), hidden)),
            );
            continue;
        }
        let carried = row.properties.carried();
        let prop = |id: PropId| carried.as_ref().and_then(|c| c.get(id as u16));
        if row.layout.is_some_and(|l| l.appearance & 0x0b == 10)
            || matches!(prop(PropId::AccessibilityOrientation), Some(Value::Str(s)) if s.with_str(|w|w.eq_ignore_ascii_case("vertical")))
        {
            continue;
        }
        let Some(tabs) = tree.tabs(&item.children) else {
            continue;
        };
        let minimize = match prop(PropId::TabBarMinimize) {
            Some(Value::Str(s)) => s.with_str(|word| match word {
                "never" => 1,
                "on-scroll-down" => 2,
                "on-scroll-up" => 3,
                _ => 0,
            }),
            _ => 0,
        };
        break (node_id, parent_id, ancestor_hidden, hidden, tabs, minimize);
    };
    let accessory = tree.accessory(tablist_parent.filter(|_| !tablist_ancestor_hidden));
    let selected_index = tabs.iter().position(|t| t.selected).unwrap_or(0) as u32;

    if emit_covered {
        side(&mut tables.sides, Covered::new(tablist_node, 1));
    }
    if accessory != 0 {
        side(
            &mut tables.sides,
            TabBarAccessory::new(accessory, tablist_node),
        );
    }
    side(
        &mut tables.sides,
        TabBar::new(
            tablist_node,
            primary_outlet,
            accessory,
            u32::from(hidden),
            selected_index,
            tabs.len() as u32,
            minimize,
        ),
    );
    for (ordinal, tab) in tabs.into_iter().enumerate() {
        let flags = u32::from(tab.selected)
            | (u32::from(tab.disabled) << 1)
            | (u32::from(tab.is_search) << 2)
            | (u32::from(tab.untitled) << 3);
        let spec = super::native::encode_chrome_spec(&tab.title, &tab.symbol, &tab.badge);
        insert(
            &mut tables.sides,
            TabBarItem::new(tab.node, tablist_node, ordinal as u32, flags),
            spec,
        );
    }
}

fn role(row: &TextNode, name: &str) -> bool {
    row.properties
        .string(StringProperty::RoleTokens)
        .is_some_and(|s| s.with_str(|value| token(value, name)))
}
fn token(value: &str, name: &str) -> bool {
    value
        .split_ascii_whitespace()
        .any(|t| t.eq_ignore_ascii_case(name))
}
fn is_hidden(row: &TextNode) -> bool {
    row.layout.is_some_and(|l| l.display == Display::None)
}
struct TabTree<'a> {
    reader: &'a ReaderProjection,
    numbers: &'a NodeNumbers,
    tables: &'a Tables,
    items: BTreeMap<u32, &'a exact_scene::Item>,
    routes: BTreeSet<u32>,
}

struct TabSpec {
    node: u32,
    title: String,
    symbol: String,
    badge: String,
    selected: bool,
    disabled: bool,
    is_search: bool,
    untitled: bool,
}

impl TabTree<'_> {
    fn row(&self, id: u32) -> Option<TextNode> {
        self.reader.get(self.numbers.resolve(self.reader, id)?)
    }
    fn children(&self, id: u32) -> &[u32] {
        self.items.get(&id).map_or(&[], |item| &item.children)
    }
    fn text(&self, id: u32) -> Option<&str> {
        self.tables
            .sides
            .texts
            .get(&u64::from(id))
            .map(|(_, s)| s.trim())
    }
    // Refuse partial projection: every visible child needs a tab role, title and icon.
    fn tabs(&self, children: &[u32]) -> Option<Vec<TabSpec>> {
        let mut tabs = Vec::new();
        for &node in children {
            let row = self.row(node)?;
            if is_hidden(&row) {
                continue;
            }
            if !role(&row, "tab") {
                return None;
            }
            let carried = row.properties.carried();
            let prop = |id: PropId| carried.as_ref().and_then(|c| c.get(id as u16));
            let mut title = "";
            let mut symbol = String::new();
            let mut badge = "";
            for &child in self.children(node) {
                if !self.items.contains_key(&child) {
                    continue;
                }
                if let Some(row) = self.row(child) {
                    if is_hidden(&row) {
                        continue;
                    }
                    if let Ok(Some(src)) = row.properties.owned(StringProperty::ImageSource) {
                        if symbol.is_empty() {
                            if let Some(name) = src.strip_prefix("symbol:") {
                                symbol = exact_schema::apple_symbol_name(name).to_owned();
                            } else if exact_core_plan::native_tables::bundled_tab_icon(&src) {
                                symbol = src;
                            }
                        }
                        continue;
                    }
                }
                if let Some(text) = self.text(child) {
                    if title.is_empty() {
                        title = text;
                    }
                } else if badge.is_empty() {
                    badge = self.first_text(child).unwrap_or_default();
                }
            }
            let untitled = title.is_empty();
            if untitled {
                title = self.tables.sides.labels.get(&u64::from(node))?.1.trim();
            }
            if symbol.is_empty() || title.is_empty() {
                return None;
            }
            tabs.push(TabSpec{
                node,title:title.into(),symbol,badge:badge.into(),untitled,
                selected:matches!(prop(PropId::AccessibilitySelected),Some(Value::Bool(true))),
                disabled:matches!(prop(PropId::Disabled),Some(Value::Bool(true))),
                is_search:matches!(prop(PropId::Rel),Some(Value::Str(s)) if s.with_str(|w| token(w,"search"))),
            });
        }
        (tabs.len() >= 2).then_some(tabs)
    }
    fn first_text(&self, root: u32) -> Option<&str> {
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if self.row(id).as_ref().is_some_and(is_hidden) {
                continue;
            }
            if let Some(s) = self.text(id).filter(|s| !s.is_empty()) {
                return Some(s);
            }
            stack.extend(self.children(id).iter().rev().copied());
        }
        None
    }
    fn accessory(&self, parent: Option<u32>) -> u32 {
        let accessory = |row: &TextNode| {
            row.properties.carried().is_some_and(|c|
            matches!(c.get(PropId::ToolbarPlacement as u16),Some(Value::Str(s)) if *s=="tab-accessory"))
        };
        if let Some(parent) = parent {
            for &id in self.children(parent) {
                if self
                    .row(id)
                    .is_some_and(|row| !is_hidden(&row) && accessory(&row))
                {
                    return id;
                }
            }
        }
        let mut stack: Vec<_> = self.tables.roots.iter().rev().copied().collect();
        while let Some(id) = stack.pop() {
            if self.routes.contains(&id) {
                continue;
            }
            if let Some(row) = self.row(id) {
                if is_hidden(&row) {
                    continue;
                }
                if accessory(&row) {
                    return id;
                }
            }
            stack.extend(self.children(id).iter().rev().copied());
        }
        0
    }
}
