//! Where a viewport stood among a list's rows, to find that row again once the list is back
//! (`Tx::keep_scrolls`). The points above a row are estimates until its rows are measured, so the
//! same number of points shows other rows in a list whose measured rows are gone.
use super::*;

/// The most rows remembered of one list. The first is the row at the viewport's leading edge, the
/// others stand in when the rows before them are gone.
const ROWS: usize = 32;

/// How far a viewport's leading edge stood past the start of one row.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RowPlace {
    key: String,
    /// Points from the row's start to the leading edge: negative for a row that starts below it.
    past: f64,
    /// The row's height then.
    height: f64,
}

impl RowPlace {
    pub(crate) fn key(&self) -> &str { &self.key }

    /// How far past the row's start the leading edge belongs, now that the row is `height` tall:
    /// as far as it was, still inside the row when it was inside, and as far past the row's end
    /// when it was past that.
    fn past_at(&self, height: f64) -> f64 {
        if self.past >= self.height {
            height + (self.past - self.height)
        } else if self.past < height || self.past <= 0.0 {
            self.past
        } else {
            (height - 1.0).max(0.0)
        }
    }

    /// Orders lists sharing a viewport by how near its leading edge their first row starts, a row
    /// starting above it before any starting below it.
    pub(crate) fn nearness(&self) -> (bool, f64) { (self.past < 0.0, self.past.abs()) }

    pub(crate) fn estimated_bytes(&self) -> usize { self.key.capacity() }
}

impl VirtualList {
    /// The rows a viewport scrolled to `scroll` shows, in order, with where it stands in each. A
    /// list wholly above it gives its last row, one wholly below it none.
    pub(crate) fn row_places(&self, scroll: f64) -> Vec<RowPlace> {
        let rows = self.row_count();
        let (offset, viewport) = (scroll - f64::from(self.top), f64::from(self.viewport));
        if rows == 0 || viewport <= 0.0 || !offset.is_finite() || offset + viewport <= 0.0 { return Vec::new(); }
        let pad = self.pad_start_f64();
        let first = self.extents.first_ending_after_with_pad(pad, offset.max(0.0)).min(rows - 1);
        (first..rows)
            .map(|r| (r, offset - pad - self.prefix(r)))
            .take_while(|&(r, past)| r == first || past > -viewport)
            .take(ROWS)
            .filter_map(|(r, past)| {
                let item = self.first_item_of_row(r);
                let key = self.keys.get(item)?.as_str().to_owned();
                Some(RowPlace { key, past, height: self.item_extent_f64(item) })
            })
            .collect()
    }

    /// The first of `places` whose row the list still has, with that row's index.
    pub(crate) fn find_place<'a>(&self, places: &'a [RowPlace]) -> Option<(&'a RowPlace, usize)> {
        places.iter().find_map(|p| Some((p, self.index_of(&p.key)?)))
    }

    /// Where item `item` starts, its list's padding included.
    pub(crate) fn item_start(&self, item: usize) -> f64 { self.pad_start_f64() + self.item_offset(item) }

    /// The offset in this list that puts the leading edge back where `place` had it in `item`.
    pub(crate) fn place_offset(&self, place: &RowPlace, item: usize) -> f64 {
        let height = if self.has_height(item) { self.item_extent_f64(item) } else { place.height };
        self.item_start(item) + place.past_at(height)
    }

    /// Takes the height `place` had for `item` until it is laid out, so a row far taller than its
    /// estimate is in the window picked around the place inside it.
    pub(crate) fn seed_place_height(&mut self, place: &RowPlace, item: usize) {
        if !self.has_height(item) { self.set_row_height(self.row_of_item(item), place.height as f32); }
    }

    /// Whether `item`'s height is measured or given by the app, not estimated.
    fn has_height(&self, item: usize) -> bool {
        let row = self.row_of_item(item);
        self.measured.get(row).is_some_and(|m| m.is_some()) || self.known_height(row).is_some()
    }
}

#[cfg(test)]
#[path = "row_place_tests.rs"]
mod tests;
