//! `Tx::keep_scrolls`: the positions of the scroll viewports that left the tree while the app
//! asked to keep them.
//!
//! They wait in a table of their own rather than in `ScrollTables::scrolls`, which is walked to
//! step, wake for and announce viewports that are there. Turned off, they go back at the start of
//! the next commit, before anything is measured; what that commit's tree doesn't have is pruned
//! with it.

use super::*;
use crate::runtime::commit::measure::ListPlace;

/// The kept positions. Off with an empty table until asked; off with a full one from the moment
/// it is turned off to the next commit, which empties it.
#[derive(Default)]
pub(in crate::runtime) struct ParkedScrolls {
    keeping: bool,
    left: HashMap<NodeId, Parked>,
}

struct Parked {
    state: ScrollState,
    /// The rows it showed of the virtual lists in it, to find them among estimated heights.
    lists: Vec<ListPlace>,
}

impl ParkedScrolls {
    /// Keeps positions from now on, or gives them back in the next commit.
    pub(in crate::runtime) fn keep(&mut self, on: bool) { self.keeping = on; }

    #[inline]
    pub(in crate::runtime) fn contains(&self, id: NodeId) -> bool { !self.left.is_empty() && self.left.contains_key(&id) }

    #[cfg(test)]
    pub(in crate::runtime) fn len(&self) -> usize { self.left.len() }

    pub(in crate::runtime) fn retained_bytes(&self) -> usize {
        self.left.values().flat_map(|p| &p.lists).fold(
            self.left.capacity().saturating_mul(size_of::<(NodeId, Parked)>() + 1),
            |bytes, list| bytes.saturating_add(size_of::<ListPlace>()).saturating_add(list.estimated_bytes()),
        )
    }
}

impl ScrollState {
    /// The same viewport at rest where it is drawn: its offset on both axes and whether it follows
    /// its end, with no motion, slack or hand left to carry on.
    fn at_rest(&self) -> ScrollState {
        let inside = |offset: f64, max: f64| if offset.is_finite() { offset.min(max).max(0.0) } else { 0.0 };
        let mut drawn = self.clone();
        drawn.fold_slack();
        ScrollState {
            offset: inside(drawn.offset, drawn.max),
            max: drawn.max,
            mode: if drawn.pinned() { ScrollMode::following() } else { ScrollMode::rest() },
            // Both say whether it follows its end from where it stands.
            let_down: drawn.let_down,
            stop: drawn.stop,
            x: AxisScroll { offset: inside(drawn.x.offset, drawn.x.max), max: drawn.x.max, flow: drawn.x.flow, motion: XMotion::Rest },
            ..ScrollState::default()
        }
    }
}

impl RuntimeCore {
    /// Before a prune drops the viewports that left the scene: parks them while the app keeps
    /// positions. Their virtual lists are still there to say which rows they showed.
    #[inline]
    pub(in crate::runtime) fn park_scrolls(&mut self) {
        if self.scroll.parked.keeping { self.park_detached(); }
    }

    fn park_detached(&mut self) {
        let gone: Vec<NodeId> = self.scroll.scrolls.keys().copied().filter(|&id| !self.scene.contains(id)).collect();
        for id in gone {
            // A finger or a trackpad still on it would take hold of it again once it is back.
            if self.pointer.touch_scroll().is_some_and(|t| t.id() == id) { *self.pointer.touch_scroll_mut() = None; }
            if self.scroll.trackpad_state().panning().is_some_and(|(pan, _)| pan == id) { *self.scroll.trackpad_mut() = trackpad::State::Idle; }
            let Some(state) = self.scroll.scrolls.remove(&id).map(|st| st.at_rest()) else { continue };
            let mut lists: Vec<ListPlace> = self.commit.virtuals.iter()
                .filter(|(_, v)| self.tree.path_ids.get(v.scroll_path.as_str()) == Some(&id))
                // A viewport that follows its end finds it whatever its rows measure.
                .filter(|(_, v)| v.horizontal || !state.pinned())
                .filter_map(|(path, v)| ListPlace::of(path, v, if v.horizontal { state.x.offset } else { state.offset }))
                .collect();
            ListPlace::sort(&mut lists);
            self.scroll.parked.left.insert(id, Parked { state, lists });
        }
    }

    /// At the start of a commit: puts the parked positions back once the app stopped keeping
    /// them, except where the viewport is there with one of its own.
    #[inline]
    pub(in crate::runtime) fn return_scrolls(&mut self) {
        if !self.scroll.parked.left.is_empty() && !self.scroll.parked.keeping { self.unpark_all(); }
    }

    fn unpark_all(&mut self) {
        for (id, Parked { state, lists }) in std::mem::take(&mut self.scroll.parked.left) {
            if let std::collections::hash_map::Entry::Vacant(slot) = self.scroll.scrolls.entry(id) {
                slot.insert(state);
                self.commit.returning.push(id, lists);
            }
        }
    }
}

#[cfg(test)]
#[path = "parked_tests.rs"]
mod tests;
