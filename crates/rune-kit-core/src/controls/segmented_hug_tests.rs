use rune::{Cx, Direction, El, ElementInfo, Env, Key, KeyEvent, Mods, Runtime, TextStyle, col, el, row, text};

use super::SegmentedControl;
use crate::{Kit, SegmentedMetrics, glyphs};

const LABELS: [&str; 3] = ["All", "Open", "A much longer label"];
const TRAILING: &str = "A long trailing element";

fn metrics_kit() -> Kit {
    let mut k = Kit::neutral(true);
    k.metrics.segmented = Some(SegmentedMetrics { padding_x: 8.0, inset: 2.0, gap: 3.0, ..SegmentedMetrics::kit(&k) });
    k
}

fn element<'a>(elements: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.01, "expected {expected}, got {actual}");
}

#[test]
fn hug_sizes_each_segment_to_its_unconstrained_content_in_wide_and_narrow_parents() {
    fn view(parent_width: &f32, _: &mut Cx<f32>) -> El {
        let k = metrics_kit();
        let font = TextStyle { line_height: 13.0, ..k.ty.ui };
        col()
            .child(
                col().key("parent").w(*parent_width).child(
                    SegmentedControl::new(&LABELS, Some(0))
                        .hug()
                        .icon(1, &glyphs::CHECK)
                        .icon(2, &glyphs::STAR)
                        .trailing(1, el().size(20.0, 12.0))
                        .trailing(2, text(TRAILING).key("trailing").font(font).wrap().shrink())
                        .build(&k)
                        .key("seg"),
                ),
            )
            .child(
                row()
                    .children(
                        LABELS
                            .iter()
                            .enumerate()
                            .map(|(i, label)| text(*label).key(format!("reference{i}")).font(font).nowrap()),
                    )
                    .child(text(TRAILING).key("reference_trailing").font(font).nowrap()),
            )
    }

    for parent_width in [600.0, 35.0] {
        let mut rt = Runtime::new(parent_width, view, (640.0, 100.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let elements = rt.elements();
        near(element(&elements, "parent").target[2], parent_width);
        let trailing_width = element(&elements, "reference_trailing").target[2];
        near(element(&elements, "trailing").target[2], trailing_width);
        let extras = [0.0, 14.0 + 6.0 + 20.0 + 6.0, 14.0 + 6.0 + trailing_width + 6.0];
        let mut widths = [0.0; LABELS.len()];
        for (i, value) in LABELS.iter().enumerate() {
            let label = elements
                .iter()
                .find(|e| e.key.as_deref() == Some("label") && e.text.as_deref() == Some(*value))
                .unwrap();
            let reference = element(&elements, &format!("reference{i}"));
            near(label.target[2], reference.target[2]);
            near(label.target[3], reference.target[3]);
            assert!(!label.text_cut && !label.wrap && !label.truncate, "{value} must stay unwrapped and uncut");
            widths[i] = element(&elements, &format!("segment{i}")).target[2];
            near(widths[i], reference.target[2] + extras[i] + 2.0 * 8.0);
        }
        assert!(widths[0] < widths[1] && widths[1] < widths[2], "{widths:?}");
        near(element(&elements, "seg").target[2], widths.iter().sum::<f32>() + 2.0 * 2.0 + 2.0 * 3.0);
    }
}

#[test]
fn hug_indicator_lands_on_each_selected_rectangle_in_ltr_and_rtl() {
    fn view(&(selected, dir): &(usize, Direction), _: &mut Cx<(usize, Direction)>) -> El {
        row().dir(dir).child(SegmentedControl::new(&LABELS, Some(selected)).hug().build(&metrics_kit()))
    }

    for dir in [Direction::Ltr, Direction::Rtl] {
        let mut rt = Runtime::new((0, dir), view, (640.0, 100.0), Env::new(true, 1.0));
        for selected in 0..LABELS.len() {
            rt.state.0 = selected;
            rt.invalidate();
            rt.frame(1.0 / 60.0);
            let elements = rt.elements();
            let indicators: Vec<_> = elements.iter().filter(|e| e.key.as_deref() == Some("indicator")).collect();
            assert_eq!(indicators.len(), 1);
            let segment = element(&elements, &format!("segment{selected}"));
            assert_eq!(indicators[0].rect, segment.rect, "{dir:?} selection {selected}");
            assert!(!indicators[0].moving, "the pill must not slide between segments");
            let first = element(&elements, "segment0").rect[0];
            let last = element(&elements, "segment2").rect[0];
            assert_eq!(first < last, dir == Direction::Ltr);
        }
    }
}

#[test]
fn fit_still_has_equal_segments_and_points_and_fill_keep_their_widths() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::neutral(true);
        col()
            .child(row().child(SegmentedControl::new(&LABELS, Some(0)).fit().build(&k).key("fit")))
            .child(row().child(SegmentedControl::new(&LABELS, Some(0)).width(Some(240.0)).build(&k).key("points")))
            .child(row().w(300.0).child(SegmentedControl::new(&LABELS, Some(0)).width(None).build(&k).key("fill")))
    }

    let mut rt = Runtime::new((), view, (640.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let elements = rt.elements();
    let fit_width = element(&elements, "fit").target[2];
    for seg in elements.iter().filter(|e| e.path.contains("/fit/") && e.role == "radio") {
        near(seg.target[2], fit_width / 3.0);
    }
    assert_eq!(elements.iter().filter(|e| e.path.contains("/fit/") && e.role == "radio").count(), 3);
    near(element(&elements, "points").target[2], 240.0);
    near(element(&elements, "fill").target[2], 300.0);
}

#[test]
fn right_arrow_selects_the_next_hug_segment() {
    fn view(selected: &usize, _: &mut Cx<usize>) -> El {
        row().child(
            SegmentedControl::new(&LABELS, Some(*selected))
                .hug()
                .on_pick(|s: &mut usize, i, _| *s = i)
                .build(&Kit::neutral(true))
                .key("seg"),
        )
    }

    let mut rt = Runtime::new(0, view, (640.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let tree = rt.accessibility_json();
    let group = &tree["children"][0];
    assert_eq!(group["role"], "radio-group");
    let radios = group["children"].as_array().unwrap();
    assert_eq!(radios.len(), LABELS.len());
    for (radio, label) in radios.iter().zip(LABELS) {
        assert_eq!(radio["role"], "radio-button");
        assert_eq!(radio["name"], label);
    }
    rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    rt.frame(0.0);
    assert!(element(&rt.elements(), "segment0").focus_visible);
    rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
    rt.frame(0.0);
    assert_eq!(rt.state, 1);
    assert!(element(&rt.elements(), "segment1").focus_visible);
}
