use super::*;

fn list(heights: &[(usize, f32)]) -> VirtualList {
    let mut v = VirtualList::default();
    v.set_estimate(20.0);
    v.set_keys((0..50).map(|i| format!("r{i}")).collect(), 0, None);
    v.viewport = 100.0;
    for &(i, h) in heights { v.set_height(&format!("r{i}"), h); }
    v
}

/// The offset `v` gives the place a viewport at `scroll` had in `left`.
fn back(left: &VirtualList, scroll: f64, v: &VirtualList) -> f64 {
    let places = left.row_places(scroll);
    let (place, item) = v.find_place(&places).expect("a row that is still there");
    v.place_offset(place, item)
}

#[test]
fn a_place_is_the_row_and_the_points_into_it_not_the_points_above() {
    let left = list(&[(0, 70.0), (1, 90.0), (2, 60.0)]);
    // 10 points into r2, which starts at 160 there and at 40 in a list with nothing measured.
    assert_eq!(back(&left, 170.0, &list(&[])), 50.0);
    assert_eq!(back(&left, 170.0, &left), 170.0);
}

#[test]
fn a_place_deep_in_a_tall_row_stays_in_that_row() {
    let left = list(&[(3, 900.0)]);
    // Unmeasured, the row counts as tall as it was; measured shorter, the place stays inside it.
    assert_eq!(back(&left, 760.0, &list(&[])), 760.0);
    assert_eq!(back(&left, 760.0, &list(&[(3, 300.0)])), 60.0 + 299.0);
}

#[test]
fn a_place_past_the_last_row_is_counted_from_its_end() {
    let left = list(&[(49, 30.0)]);
    let end = left.extent();
    assert_eq!(back(&left, end + 15.0, &list(&[(49, 80.0)])), list(&[(49, 80.0)]).extent() + 15.0);
}

#[test]
fn the_next_row_shown_stands_in_for_one_that_is_gone() {
    let left = list(&[(0, 50.0)]);
    let mut v = list(&[]);
    v.set_keys((0..50).filter(|&i| i != 4).map(|i| format!("r{i}")).collect(), 1, None);
    // 5 points into r4: r5 starts 15 below the viewport's top.
    assert_eq!(back(&left, 115.0, &v), 80.0 - 15.0);
    assert!(left.row_places(-101.0).is_empty(), "a list below the viewport has no row in it");
}
