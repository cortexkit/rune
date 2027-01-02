use rune::{AdapterInfo, Cx, DeviceType, Direction, El, ElementInfo, Env, Key, KeyEvent, Mods, RendererKind, Runtime, TextStyle, col, el, memo, row, text};

use super::SegmentedControl;
use crate::{Kit, SegmentedMetrics, State, glyphs};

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
        assert_landed(&elements, "segment0");
    }
}

struct HugCase {
    selected: Option<usize>,
    dir: Direction,
    instant: bool,
}

fn hug_view(s: &HugCase, _: &mut Cx<HugCase>) -> El {
    row().dir(s.dir).child(
        SegmentedControl::new(&LABELS, s.selected)
            .hug()
            .on_pick(|s: &mut HugCase, i, tx| {
                s.selected = Some(i);
                if s.instant {
                    tx.instant();
                }
            })
            .build(&metrics_kit()),
    )
}

fn pick<S: 'static>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

fn simulate_gpu<S: 'static>(rt: &mut Runtime<S>) {
    rt.core_mut().set_gpu_adapter_info(Some(AdapterInfo::new(DeviceType::IntegratedGpu, rune::gpu::Backend::Vulkan).into()));
}

fn assert_landed(elements: &[ElementInfo], key: &str) {
    let pill = element(elements, "indicator");
    let seg = element(elements, key);
    assert_eq!(elements.iter().filter(|e| e.key.as_deref() == Some("indicator")).count(), 1);
    assert_eq!(pill.rect, seg.rect);
    assert!(!pill.moving);
}

fn stationary_rects(elements: &[ElementInfo]) -> Vec<[f32; 4]> {
    elements
        .iter()
        .filter(|e| e.role == "radio" || e.key.as_deref() == Some("label"))
        .map(|e| e.rect)
        .collect()
}

#[test]
fn hug_indicator_glides_in_ltr_and_rtl_without_moving_the_segments_or_labels() {
    for dir in [Direction::Ltr, Direction::Rtl] {
        let mut rt = Runtime::new(HugCase { selected: Some(0), dir, instant: false }, hug_view, (640.0, 100.0), Env::new(true, 1.25));
        simulate_gpu(&mut rt);
        rt.frame(0.0);
        let first = rt.elements();
        assert_landed(&first, "segment0");
        let from = element(&first, "segment0").rect;
        let to = element(&first, "segment2").rect;
        assert_eq!(from[0] < to[0], dir == Direction::Ltr);
        let stationary = stationary_rects(&first);

        pick(&mut rt, "segment2");
        rt.frame(0.0);
        let picked = rt.elements();
        let pill = element(&picked, "indicator");
        assert_eq!(pill.target, element(&first, "segment2").target);
        assert_eq!(pill.rect, from);
        let mut prev = from;
        for _ in 0..4 {
            rt.frame(1.0 / 120.0);
            let elements = rt.elements();
            assert_eq!(rt.state.selected, Some(2));
            let pill = element(&elements, "indicator");
            assert_eq!(pill.target, element(&first, "segment2").target);
            assert!((pill.rect[0] - to[0]).abs() < (prev[0] - to[0]).abs());
            assert!(pill.rect[2] > prev[2] && pill.rect[2] < to[2], "{:?}", pill.rect);
            assert!(pill.moving);
            assert_eq!(stationary_rects(&elements), stationary);
            prev = pill.rect;
        }

        pick(&mut rt, "segment1");
        rt.frame(0.0);
        let elements = rt.elements();
        assert_eq!(rt.state.selected, Some(1));
        assert_eq!(element(&elements, "indicator").rect, prev, "retarget starts at the displayed rectangle");
        assert_eq!(stationary_rects(&elements), stationary);
        for _ in 0..120 {
            rt.frame(1.0 / 60.0);
            assert_eq!(stationary_rects(&rt.elements()), stationary);
        }
        assert_landed(&rt.elements(), "segment1");
    }
}

#[test]
fn hug_indicator_motion_gate() {
    use rune::motion_gate::{self, Job, Run};

    let jobs = [Direction::Ltr, Direction::Rtl].into_iter().map(|dir| {
        (format!("segmented-hug/{dir:?}"), Box::new(move || {
            let mut rt = Runtime::new(HugCase { selected: Some(0), dir, instant: false }, hug_view, (640.0, 100.0), Env::new(true, 1.25));
            simulate_gpu(&mut rt);
            let mut run = Run::new(rt, 120.0);
            run.step_n(4);
            run.act("pick long segment", |rt| pick(rt, "segment2"));
            run.step_n(6);
            run.act("retarget to middle segment", |rt| pick(rt, "segment1"));
            run.play(1.0);
            run.quiet();
            run.step_n(4);
            run.rec
        }) as Job)
    }).collect();
    motion_gate::gate_rows(jobs, &[]);
}

#[test]
fn hug_indicator_lands_in_the_pick_frame_when_motion_is_disabled() {
    for (instant, reduced, gpu) in [(true, false, true), (false, true, true), (false, false, false)] {
        let mut rt = Runtime::new(HugCase { selected: Some(0), dir: Direction::Ltr, instant }, hug_view, (640.0, 100.0), Env::new(true, 1.0));
        if gpu {
            simulate_gpu(&mut rt);
        } else {
            rt.set_renderer_kind(RendererKind::Cpu);
        }
        rt.set_system_reduced_motion(reduced);
        rt.frame(0.0);
        pick(&mut rt, "segment2");
        rt.frame(1.0 / 120.0);
        assert_eq!(rt.state.selected, Some(2));
        assert_landed(&rt.elements(), "segment2");
    }
}

#[derive(Default)]
struct ReflowCase {
    selected: usize,
    version: u8,
    hidden: bool,
}

fn reflow_view(s: &ReflowCase, _: &mut Cx<ReflowCase>) -> El {
    let labels: &[&str] = match s.version {
        0 => &LABELS,
        1 => &["A longer first label", LABELS[1], LABELS[2]],
        _ => &["A longer first label", LABELS[1]],
    };
    col()
        .child(row().w_full().justify_end().child(memo("hug-memo", (s.selected, s.version), || {
            SegmentedControl::new(labels, Some(s.selected))
                .hug()
                .on_pick(|s: &mut ReflowCase, i, _| s.selected = i)
                .build(&metrics_kit())
        }).hidden(s.hidden)))
        .child(el().key("change-labels").size(30.0, 20.0).on_press(|s: &mut ReflowCase| {
            s.version = (s.version + 1) % 3;
            if s.version == 2 {
                s.selected = 1;
            }
        }))
        .child(el().key("toggle-memo").size(30.0, 20.0).on_press(|s: &mut ReflowCase| {
            s.hidden = !s.hidden;
            if !s.hidden {
                s.selected = 1;
            }
        }))
}

#[test]
fn hug_reflow_and_memo_wake_land_even_during_an_active_glide() {
    let mut rt = Runtime::new(ReflowCase::default(), reflow_view, (640.0, 100.0), Env::new(true, 1.0));
    simulate_gpu(&mut rt);
    rt.frame(0.0);
    for (segment, next) in [("segment2", "segment2"), ("segment0", "segment1")] {
        pick(&mut rt, segment);
        rt.frame(1.0 / 60.0);
        assert!(element(&rt.elements(), "indicator").moving);
        pick(&mut rt, "change-labels");
        rt.frame(0.0);
        assert_landed(&rt.elements(), next);
    }
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("segment2")));

    pick(&mut rt, "segment0");
    rt.frame(1.0 / 60.0);
    assert!(element(&rt.elements(), "indicator").moving);
    let previous_x = element(&rt.elements(), "segment0").rect[0];
    rt.set_viewport((500.0, 100.0), 1.0);
    rt.frame(0.0);
    assert_ne!(element(&rt.elements(), "segment0").rect[0], previous_x);
    assert_landed(&rt.elements(), "segment0");

    pick(&mut rt, "segment1");
    rt.frame(1.0 / 60.0);
    assert!(element(&rt.elements(), "indicator").moving);
    pick(&mut rt, "toggle-memo");
    rt.frame(0.0);
    pick(&mut rt, "toggle-memo");
    rt.frame(0.0);
    assert_landed(&rt.elements(), "segment1");

    pick(&mut rt, "change-labels");
    rt.frame(0.0);
    assert!(rt.find("segment2").is_some());
    assert_landed(&rt.elements(), "segment1");
}

#[test]
fn hug_omits_an_empty_selection_and_keeps_a_programmatically_selected_disabled_pill() {
    fn view(s: &Option<usize>, _: &mut Cx<Option<usize>>) -> El {
        SegmentedControl::new(&LABELS, *s)
            .hug()
            .segment_state(1, State::Disabled)
            .on_pick(|s: &mut Option<usize>, i, _| *s = Some(i))
            .build(&metrics_kit())
    }

    let mut rt = Runtime::new(None, view, (640.0, 100.0), Env::new(true, 1.0));
    simulate_gpu(&mut rt);
    rt.frame(0.0);
    pick(&mut rt, "segment1");
    rt.frame(0.0);
    assert_eq!(rt.state, None);
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("indicator")));

    pick(&mut rt, "segment0");
    rt.frame(0.0);
    assert_eq!(rt.state, Some(0));
    assert_landed(&rt.elements(), "segment0");

    rt.state = Some(1);
    rt.invalidate();
    rt.frame(1.0 / 120.0);
    let elements = rt.elements();
    let pill = element(&elements, "indicator");
    assert_eq!(pill.target, element(&elements, "segment1").target);
    assert!(pill.moving);
    for _ in 0..120 {
        rt.frame(1.0 / 60.0);
    }
    let elements = rt.elements();
    assert_landed(&elements, "segment1");
    assert_eq!(element(&elements, "indicator").layer_opacity, 1.0);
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
