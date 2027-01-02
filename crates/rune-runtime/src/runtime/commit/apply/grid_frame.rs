//! Frame motion for an overlay moving between cells of a stationary grid.

use super::*;
use crate::el::data::{StableGridFrame, stable_grid_frame};

#[inline]
pub(super) fn key(node: &Node) -> Option<StableGridFrame> {
    node.cold.get().and_then(|c| stable_grid_frame(&c.data))
}

impl RuntimeCore {
    #[cold]
    #[inline(never)]
    pub(super) fn land_grid_frame(
        &self,
        layout: &LayoutEngine,
        old: types::OldTreeView<'_>,
        slot: usize,
        prev_slot: Option<usize>,
        content_key: StableGridFrame,
        window_step: bool,
    ) -> bool {
        if window_step || self.gpu_adapter_info().is_none_or(|a| {
            a.backend == rune_core::Backend::Noop || a.device_type == rune_core::DeviceType::Cpu
        }) {
            return true;
        }
        let tree = &self.tree;
        let Some(prev_slot) = prev_slot else { return true };
        let Some(parent) = tree.parent_of(slot) else { return true };
        let Some(prev_parent) = old.old_parent_of(prev_slot) else { return true };
        if old.old_node(prev_slot).and_then(key) != Some(content_key)
            || old.old_node(prev_parent).is_none_or(|n| n.id != tree.node(parent).id)
        {
            return true;
        }
        let prev_geom = tree.prev_geom(layout);
        let geom = apply_geom(tree, layout);
        // Compare layout targets, not presentation. Only the overlay's target changes
        // when selection moves to another cell of the same grid.
        prev_geom.local_old(&old, prev_parent) != geom.local_tree(tree, parent)
            || !old.old_children(prev_parent)
                .filter(|&s| s != prev_slot && old.old_is_present(s))
                .filter_map(|s| Some((old.old_node(s)?.id, prev_geom.local_old(&old, s))))
                .eq(tree.children(parent)
                    .filter(|&s| s != slot && tree.is_present(s))
                    .map(|s| (tree.node(s).id, geom.local_tree(tree, s))))
    }
}
