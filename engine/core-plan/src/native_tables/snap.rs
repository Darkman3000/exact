//! A snap area uses coordinates relative to its nearest scrolling ancestor.
use alloc::{
    boxed::Box,
    collections::{BTreeMap, BTreeSet},
    string::String,
    vec::Vec,
};
use exact_core::style_ir::{
    literal::{scroll_snap_align_along, scroll_snap_type_axes, SNAP_STOP_ALWAYS},
    ComputedStyle, StylePropId, StyleValue,
};
use exact_core::{scene_delta::TextNode, scene_names::PublishedRows, CoreSession, SlotId};
use exact_scene::{flag::SCROLLS, Side, Sides, Tables};

pub struct Snap {
    pub(crate) link: fn(&mut CoreSession, &crate::Counts),
    pub publish: fn(&CoreSession, &TextNode, u32, &dyn Fn(SlotId) -> bool, &mut Sides),
    pub expand: fn(&CoreSession, &Tables, &PublishedRows, &mut Vec<TextNode>),
}

pub(super) const LINK: &Snap = &Snap {
    publish,
    expand,
    link: |core, used| {
        if used.keys().any(|key| {
            key.starts_with("style.scroll_padding_") || key.starts_with("style.scroll_margin_")
        }) {
            core.link_snap_spacing(Box::new(Spacing::default()));
        }
    },
};

type Edges = [[Option<StyleValue>; 4]; 2];

fn edges(style: &ComputedStyle) -> Edges {
    [StylePropId::SCROLL_PADDING, StylePropId::SCROLL_MARGIN]
        .map(|props| props.map(|p| style.extension(p)))
}

// Keep the first values only while they differ. Several bindings can
// restyle one box before the turn settles.
#[derive(Default)]
struct Spacing(BTreeMap<SlotId, Edges>);

impl exact_core::layout_seam::SnapSpacing for Spacing {
    fn restyle(&mut self, id: SlotId, old: &ComputedStyle, new: &ComputedStyle) {
        let before = edges(old);
        let after = edges(new);
        if before != after && *self.0.entry(id).or_insert(before) == after {
            self.0.remove(&id);
        }
    }

    fn changed(&self, id: SlotId) -> bool {
        self.0.contains_key(&id)
    }

    fn clear(&mut self) {
        self.0.clear();
    }
}

impl crate::Links {
    pub fn snap(&self, used: &crate::Counts) -> Option<&'static Snap> {
        self.native.and_then(|n| n.snap).filter(|_| {
            used.contains_key("style.scroll_snap_type")
                || used.contains_key("style.scroll_snap_align")
        })
    }
}

fn bits(core: &CoreSession, id: SlotId) -> u8 {
    core.reader_extended(id).map_or(0, |e| e.snap)
}

fn port(
    core: &CoreSession,
    row: &TextNode,
    scrolls: &dyn Fn(SlotId) -> bool,
) -> Option<(u32, u8, [f32; 2])> {
    let reader = core.reader();
    let [mut x, mut y, ..] = row.frame();
    let mut id = row.layout?.parent?;
    loop {
        if scrolls(id) {
            return Some((reader.number(id)?, bits(core, id), [x, y]));
        }
        let parent = reader.get(id)?;
        let [dx, dy, ..] = parent.frame();
        x += dx;
        y += dy;
        id = parent.layout?.parent?;
    }
}

fn publish(
    core: &CoreSession,
    row: &TextNode,
    node: u32,
    scrolls: &dyn Fn(SlotId) -> bool,
    sides: &mut Sides,
) {
    let slot = row.id;
    let snap = bits(core, slot);
    if snap == 0 {
        return;
    }
    let (x, y, mandatory) = scroll_snap_type_axes(snap);
    if x || y {
        let [top, right, bottom, left] =
            super::scroll_edges(core, slot, false).map(|v| v as f32 / 64.);
        let row = exact_scene::SnapPort::new(
            node,
            u32::from(x) | u32::from(y) << 1,
            u32::from(mandatory),
            top,
            right,
            bottom,
            left,
        );
        exact_scene::SnapPort::of_mut(sides).insert(row.key(), (row, String::new()));
    }
    let align = snap >> 4;
    if align == 0 {
        return;
    }
    let Some((owner, owner_type, [dx, dy])) = port(core, row, scrolls) else {
        return;
    };
    let (px, py, _) = scroll_snap_type_axes(owner_type);
    let axis = |enabled: bool, vertical: bool| {
        if enabled {
            u32::from(scroll_snap_align_along(align, vertical))
        } else {
            0
        }
    };
    let (x_align, y_align) = (axis(px, false), axis(py, true));
    if x_align != 0 || y_align != 0 {
        let frame = row.frame();
        let [top, right, bottom, left] =
            super::scroll_edges(core, slot, true).map(|v| v as f32 / 64.);
        let row = exact_scene::SnapArea::new(
            node,
            owner,
            u32::from(snap & SNAP_STOP_ALWAYS != 0),
            x_align,
            y_align,
            dx - left,
            dy - top,
            (frame[2] + left + right).max(0.),
            (frame[3] + top + bottom).max(0.),
        );
        exact_scene::SnapArea::of_mut(sides).insert(row.key(), (row, String::new()));
    }
}

/// A moved wrapper or a change of axes can change an area's scene row
/// without changing its local frame. New nodes already publish their rows.
fn expand(core: &CoreSession, held: &Tables, rows: &PublishedRows, updates: &mut Vec<TextNode>) {
    let mut pending = Vec::new();
    for row in updates.iter() {
        let Some(at) = rows.index(row.id) else {
            continue;
        };
        let old = &held.items[at];
        if old.children.is_empty() {
            continue;
        }
        let node = old.node;
        if node.flags & SCROLLS != 0 {
            let (x, y, _) = scroll_snap_type_axes(bits(core, row.id));
            let axes = u32::from(x) | u32::from(y) << 1;
            let was = held
                .sides
                .snapports
                .get(&u64::from(node.node))
                .map_or(0, |(port, _)| port.axes);
            if axes == was {
                continue;
            }
        } else if row.frame()[..2] == [node.x, node.y] {
            continue;
        }
        pending.extend_from_slice(&old.children);
    }
    if pending.is_empty() {
        return;
    }
    let reader = core.reader();
    // The core supplies the original edits in slot order.
    let original = updates.len();
    let mut visited = BTreeSet::new();
    while let Some(node) = pending.pop() {
        if !visited.insert(node) {
            continue;
        }
        let Some(id) = reader.resolve(node) else {
            continue;
        };
        if bits(core, id) >> 4 != 0
            && updates[..original]
                .binary_search_by_key(&id.slot, |r| r.id.slot)
                .is_err()
        {
            updates.push(reader.get(id).expect("resolved snap area"));
        }
        if let Some(at) = rows.index(id) {
            let item = &held.items[at];
            if item.node.flags & SCROLLS == 0 {
                pending.extend_from_slice(&item.children);
            }
        }
    }
}
