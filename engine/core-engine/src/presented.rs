//! Route allocations from the last acknowledged scene.
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use exact_core_plan::host_facts::RouteAllocation;
use exact_scene::{Revision, Snapshot, Table};

#[derive(Default)]
pub(super) struct Presented {
    widths: BTreeMap<u32, f32>,
    pub dirty: bool,
}

impl Presented {
    pub fn observe(&mut self, revision: &Revision) {
        #[cfg(all(exact_native, exact_host_appkit))]
        if !revision.covered.is_empty()
            || revision
                .removals
                .iter()
                .any(|r| r.table == Table::Covered as u32)
        {
            self.dirty = true;
        }
        self.dirty |= revision.header.whole != 0
            || !revision.entries.is_empty()
            || revision.removals.iter().any(|r| {
                r.table == Table::Entry as u32
                    || (r.table == Table::Node as u32 && self.widths.contains_key(&(r.key as u32)))
            })
            || revision
                .nodes
                .iter()
                .any(|n| self.widths.get(&n.node).is_some_and(|&w| w != n.width));
    }

    pub fn sample(&mut self, scene: &Snapshot) -> Vec<RouteAllocation> {
        let mut layers = BTreeMap::<_, Vec<_>>::new();
        let entries = scene.entries();
        #[cfg(exact_native)]
        let tabbed = entries.iter().any(|(e, _)| e.stack().is_some());
        let mut first = 0;
        for &(entry, _) in entries {
            #[cfg(exact_native)]
            if tabbed && entry.stack().is_none() {
                continue;
            }
            if entry.presentation == exact_scene::Presentation::FullScreen as u32 {
                first = first.max(entry.modal_group);
            }
            layers.entry(entry.modal_group).or_default().push(entry);
        }
        self.widths.clear();
        let mut result = Vec::new();
        // Keep each sheet's backdrop. Input coverage still considers all layers.
        for (_, layer) in layers.range(first..) {
            let hidden = Snapshot::covered_entry_roots(layer.iter().copied());
            for e in layer.iter().filter(|e| !hidden.contains(&e.node)) {
                #[cfg(all(exact_native, exact_host_appkit))]
                if scene
                    .rows::<exact_scene::Covered>()
                    .get(&u64::from(e.node))
                    .is_some_and(|(row, _)| row.whole != 0)
                {
                    continue;
                }
                if let Some(item) = scene.item(e.node) {
                    self.widths.insert(e.node, item.node.width);
                    result.push(RouteAllocation {
                        visit: e.visit,
                        interactive: !scene.navigation_covered(e.node),
                        width: item.node.width,
                    });
                }
            }
        }
        result
    }
}
