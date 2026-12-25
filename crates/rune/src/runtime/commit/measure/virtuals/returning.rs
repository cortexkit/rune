//! Virtual lists back in a viewport whose position was parked (`Tx::keep_scrolls`): the row at
//! its leading edge is put back there, whatever the rows above it measure this time.
//!
//! Until a list's rows are laid out again their heights are estimates, so the offset the viewport
//! left at shows other rows. For the commit that brings it back, each list picks its window
//! around the row it remembers, and once a pass is laid out the viewport's offset follows that
//! row. From the next commit on, the usual anchor holds what is on screen.

use super::*;
use crate::el::virtual_list::{RowPlace, VirtualList};

/// Where a parked viewport stood in one of its lists.
#[derive(Clone, Debug)]
pub(in crate::runtime) struct ListPlace {
    path: String,
    horizontal: bool,
    rows: Vec<RowPlace>,
}

impl ListPlace {
    /// Where the viewport scrolled to `scroll` stands in `list` at `path`; none for a list it
    /// doesn't reach.
    pub(in crate::runtime) fn of(path: &str, list: &VirtualList, scroll: f64) -> Option<Self> {
        let rows = list.row_places(scroll);
        (!rows.is_empty()).then(|| Self { path: path.to_owned(), horizontal: list.horizontal, rows })
    }

    /// Puts the list whose row lies nearest the leading edge first: the offset follows that one.
    /// Of a list and one inside its row, that is the inner one.
    pub(in crate::runtime) fn sort(lists: &mut [ListPlace]) {
        lists.sort_by(|a, b| {
            let ((a_below, a_far), (b_below, b_far)) = (a.rows[0].nearness(), b.rows[0].nearness());
            a_below.cmp(&b_below).then(a_far.total_cmp(&b_far)).then(b.path.len().cmp(&a.path.len()))
        });
    }

    pub(in crate::runtime) fn estimated_bytes(&self) -> usize {
        self.rows.iter().fold(
            self.path.capacity().saturating_add(self.rows.capacity().saturating_mul(size_of::<RowPlace>())),
            |bytes, row| bytes.saturating_add(row.estimated_bytes()),
        )
    }
}

struct Viewport {
    id: NodeId,
    lists: Vec<ListPlace>,
}

/// The viewports put back at the start of this commit, until its rows are laid out. Empty in
/// every other commit.
#[derive(Default)]
pub(in crate::runtime) struct Returning {
    viewports: Vec<Viewport>,
}

/// Where a list picks its window from: the row it remembers and the offset it has there.
pub(super) struct Returned {
    pub(super) place: RowPlace,
    pub(super) item: usize,
    pub(super) offset: f64,
}

impl Returning {
    #[inline]
    pub(in crate::runtime) fn is_empty(&self) -> bool { self.viewports.is_empty() }

    pub(in crate::runtime) fn push(&mut self, id: NodeId, lists: Vec<ListPlace>) {
        if !lists.is_empty() { self.viewports.push(Viewport { id, lists }); }
    }

    pub(in crate::runtime) fn finish(&mut self) {
        if !self.viewports.is_empty() { self.viewports = Vec::new(); }
    }

    /// Whether a remembered row places viewport `id` on this axis.
    pub(super) fn holds(&self, id: NodeId, horizontal: bool) -> bool {
        self.viewports.iter().any(|vp| vp.id == id && vp.lists.iter().any(|l| l.horizontal == horizontal))
    }

    /// Leaves viewport `id` to what holds it on this axis: its end, or a request.
    pub(super) fn yield_axis(&mut self, id: NodeId, horizontal: bool) {
        for vp in self.viewports.iter_mut().filter(|vp| vp.id == id) {
            vp.lists.retain(|l| l.horizontal != horizontal);
        }
    }

    /// The remembered row of `list` at `path` in viewport `id`, if the list still has one.
    pub(super) fn find(&self, id: NodeId, path: &str, list: &VirtualList) -> Option<Returned> {
        let vp = self.viewports.iter().find(|vp| vp.id == id)?;
        let kept = vp.lists.iter().find(|l| l.path == path && l.horizontal == list.horizontal)?;
        let (place, item) = list.find_place(&kept.rows)?;
        Some(Returned { place: place.clone(), item, offset: list.place_offset(place, item).max(0.0) })
    }

    /// Once a pass is laid out: moves each viewport in `nodes` to where its remembered row has it
    /// now, and says whether that reaches rows the pass didn't mount.
    pub(super) fn settle(
        &mut self,
        virtuals: &mut HashMap<String, VirtualList>,
        scrolls: &mut HashMap<NodeId, ScrollState>,
        mounted: impl Fn(&str) -> Option<NodeId>,
    ) -> bool {
        let mut retry = false;
        for vp in &mut self.viewports {
            for horizontal in [false, true] {
                // The lists of this viewport the pass laid out, remembered or not.
                let laid = |path: &str, v: &VirtualList| {
                    v.horizontal == horizontal && mounted(&v.scroll_path) == Some(vp.id) && mounted(path).is_some()
                };
                let found = vp.lists.iter().enumerate().filter(|(_, l)| l.horizontal == horizontal).find_map(|(i, l)| {
                    let v = virtuals.get(&l.path).filter(|v| laid(&l.path, v))?;
                    let (place, item) = v.find_place(&l.rows)?;
                    Some((i, (f64::from(v.top) + v.place_offset(place, item)).max(0.0)))
                });
                let Some((leading, offset)) = found else {
                    // Every row it remembers is gone: its lists settle as any other's.
                    let known = vp.lists.len();
                    vp.lists.retain(|l| l.horizontal != horizontal || !virtuals.get(&l.path).is_some_and(|v| laid(&l.path, v)));
                    retry |= vp.lists.len() != known;
                    continue;
                };
                if let Some(st) = scrolls.get_mut(&vp.id) {
                    if horizontal { st.x.offset = offset; } else { st.offset = offset; }
                }
                // Where it stands in its other lists follows from that, for another pass to pick
                // their windows by: a list in a row is laid out only now.
                for (_, l) in vp.lists.iter_mut().enumerate().filter(|(i, l)| *i != leading && l.horizontal == horizontal) {
                    if let Some(v) = virtuals.get(&l.path).filter(|v| laid(&l.path, v)) {
                        let rows = v.row_places(offset);
                        if !rows.is_empty() { l.rows = rows; }
                    }
                }
                for (path, v) in virtuals.iter_mut() {
                    if !laid(path, v) { continue; }
                    let (at, pinned) = v.locate(offset, false);
                    retry |= v.viewport_uncovered(at, pinned);
                }
            }
        }
        retry
    }
}
