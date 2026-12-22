//! Project each parent's children from the settled snapshot.
use super::{push_ids, push_u32};
use exact_scene::{flag, Revision, Snapshot, Table};
use std::collections::HashMap;

// A rank edit can leave every node and every structural child list unchanged.
pub(super) fn restack(
    snapshot: &Snapshot,
    rev: &Revision,
    sent: &mut HashMap<u32, Vec<u32>>,
    mut changed: impl FnMut(u32),
) {
    // Replacing a node also drops its old rank without a separate side-row removal.
    let cleared = rev
        .removals
        .iter()
        .filter(|r| matches!(Table::of(r.table), Some(Table::PaintOrder | Table::Node)));
    for child in rev
        .stacking
        .iter()
        .map(|r| r.node)
        .chain(cleared.map(|r| r.key as u32))
    {
        if let Some(parent) = snapshot.parent(child) {
            if sent.remove(&parent).is_some() {
                changed(parent);
            }
        }
    }
}

pub(super) fn encode(buf: &mut Vec<u8>, snapshot: &Snapshot, children: &[u32]) {
    if crate::core_engine::PAINT_ORDER {
        if let Some(ranked) = snapshot.rank_children(children, &mut [(0, 0); 16], &mut Vec::new()) {
            // The high bit marks two lists of the same length, paint first and reading second.
            push_u32(buf, children.len() as u32 | (1 << 31));
            for &(_, id) in ranked {
                push_u32(buf, id);
            }
            for &id in children {
                push_u32(buf, id);
            }
            return;
        }
    }
    push_ids(buf, children);
}

pub(super) fn scroll_extent(snap: &Snapshot, item: &exact_scene::Item) -> (f32, f32) {
    let (w, h) = snap
        .row::<exact_scene::ScrollExtent>(item.node.node)
        .map_or((0., 0.), |(e, _)| (e.width, e.height));
    if w > 0. && h > 0. {
        return (w, h);
    }
    let (iw, ih) = child_extent(snap, &item.children, 0., 0.);
    (if w > 0. { w } else { iw }, if h > 0. { h } else { ih })
}

fn child_extent(snap: &Snapshot, ids: &[u32], ox: f32, oy: f32) -> (f32, f32) {
    let mut mw = 0.0f32;
    let mut mh = 0.0f32;
    for &id in ids {
        let Some(item) = snap.item(id) else {
            continue;
        };
        let x = ox + item.node.x;
        let y = oy + item.node.y;
        mw = mw.max(x + item.node.width);
        mh = mh.max(y + item.node.height);
        if item.node.flags & flag::SCROLLS == 0 && !item.children.is_empty() {
            let (iw, ih) = child_extent(snap, &item.children, x, y);
            mw = mw.max(iw);
            mh = mh.max(ih);
        }
    }
    (mw, mh)
}
