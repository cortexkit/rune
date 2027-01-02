use rune_runtime::runtime::paint::spatial::with_spatial_nodes_enabled;

use crate::render::{Instance, Kind};
use crate::{Color, Cx, Direction, El, Env, Runtime, ScrollSpec, col, el, row};

#[derive(Clone, Copy, Debug)]
enum Ring {
    Explicit,
    Within,
    VisibleWithin,
    For,
    View,
    System,
}

fn ring_instances<S: 'static>(rt: &Runtime<S>) -> impl Iterator<Item = &Instance> {
    rt.instances().iter().filter(|q| {
        q.kind() == Some(Kind::Rect) && q.fill == [0.0; 4] && q.border[3] > 0.0 && q.params[0] > 0.0
    })
}

fn ring<S: 'static>(rt: &Runtime<S>) -> &Instance {
    let mut rings = ring_instances(rt);
    let q = rings.next().expect("visible focus ring");
    assert!(rings.next().is_none(), "expected only one ring");
    q
}

fn focus<S: 'static>(rt: &mut Runtime<S>, key: &str, keyboard: bool) {
    let path = rt
        .core()
        .tree
        .iter_nodes()
        .find(|n| n.key.as_deref() == Some(key))
        .unwrap()
        .path
        .to_string();
    rt.set_focus(Some(path), keyboard);
    rt.frame(0.0);
}

fn edges(q: &Instance) -> [f32; 4] {
    let [x, y, w, h] = q.rect;
    [x, y, x + w, y + h]
}

fn assert_edges(actual: [f32; 4], expected: [f32; 4]) {
    assert!(
        actual
            .into_iter()
            .zip(expected)
            .all(|(a, e)| (a - e).abs() < 0.001),
        "{actual:?} != {expected:?}"
    );
}

struct Fixture {
    kind: Ring,
    rect: [f32; 4],
    rtl: bool,
    clip: bool,
    rounded: bool,
}

fn fixture(s: &Fixture, cx: &mut Cx<Fixture>) -> El {
    let color = Color::WHITE;
    let [x, y, w, h] = s.rect;
    let mut control = el().size(w, h).radius(8.0);
    if !s.rtl {
        control = control.absolute(x, y);
    }
    control = match s.kind {
        Ring::Explicit => control
            .key("target")
            .focusable(true)
            .focus_ring(2.0, 1.0, color),
        Ring::Within => control.focus_within_ring(2.0, 1.0, color).child(
            el().key("target")
                .size(8.0, 8.0)
                .focusable(true)
                .no_focus_ring(),
        ),
        Ring::VisibleWithin => control.focus_visible_within_ring(2.0, 1.0, color).child(
            el().key("target")
                .size(8.0, 8.0)
                .focusable(true)
                .no_focus_ring(),
        ),
        Ring::For => control.focus_ring_for("target", 2.0, 1.0, color),
        Ring::View => {
            cx.focus_ring(2.0, 1.0, color);
            control.key("target").focusable(true)
        }
        Ring::System => control.key("target").focusable(true),
    };
    let mut port = row().size(96.0, 80.0).items_center();
    if s.rtl {
        port = port.dir(Direction::Rtl);
    }
    if s.rounded {
        port = port.clip_rounded(12.0);
    } else if s.clip {
        port = port.clip_soft(0.0);
    }
    let mut root = col().padding(20.0).child(port.child(control));
    if matches!(s.kind, Ring::For) {
        root = root.child(
            el().key("target")
                .size(8.0, 8.0)
                .focusable(true)
                .no_focus_ring(),
        );
    }
    root
}

fn painted(
    kind: Ring,
    rect: [f32; 4],
    scale: f32,
    rtl: bool,
    clip: bool,
    rounded: bool,
) -> Instance {
    let mut rt = Runtime::new(
        Fixture {
            kind,
            rect,
            rtl,
            clip,
            rounded,
        },
        fixture,
        (160.0, 140.0),
        Env::new(true, scale),
    );
    rt.frame(0.0);
    focus(&mut rt, "target", !matches!(kind, Ring::Within));
    *ring(&rt)
}

#[test]
fn focus_ring_clip_keeps_each_flush_side() {
    for scale in [1.0, 1.25, 1.5] {
        for (rect, flush) in [
            ([0.0, 20.0, 40.0, 40.0], [true, false, false, false]),
            ([56.0, 20.0, 40.0, 40.0], [false, false, true, false]),
            ([28.0, 0.0, 40.0, 40.0], [false, true, false, false]),
            ([28.0, 40.0, 40.0, 40.0], [false, false, false, true]),
            ([0.0, 0.0, 96.0, 80.0], [true; 4]),
        ] {
            let clipped = painted(Ring::Explicit, rect, scale, false, true, false);
            let open = painted(Ring::Explicit, rect, scale, false, false, false);
            let clip = [20.0 * scale, 20.0 * scale, 116.0 * scale, 100.0 * scale];
            let want = std::array::from_fn(|i| if flush[i] { clip[i] } else { edges(&open)[i] });
            assert_edges(edges(&clipped), want);
            assert_eq!(clipped.params[0], open.params[0]);
        }
    }
}

#[test]
fn focus_ring_clip_all_kinds_and_rtl() {
    for kind in [
        Ring::Explicit,
        Ring::Within,
        Ring::VisibleWithin,
        Ring::For,
        Ring::View,
        Ring::System,
    ] {
        let q = painted(kind, [0.0, 0.0, 40.0, 40.0], 1.25, true, true, false);
        assert_eq!(
            edges(&q)[2],
            q.clip[2],
            "{kind:?}: RTL leading edge is physical right"
        );
        assert!(
            edges(&q)[0] < 76.0 * 1.25,
            "{kind:?}: the other side is still outside the control"
        );
    }
}

#[test]
fn focus_ring_clip_preserves_open_cut_and_tiny_geometry() {
    let kind = Ring::Explicit;
    let rect = [20.0, 20.0, 44.0, 40.0];
    let open = painted(kind, rect, 1.25, false, false, false);
    let clipped = painted(kind, rect, 1.25, false, true, false);
    assert_eq!(clipped.rect, open.rect);
    assert_eq!(clipped.radii, open.radii);

    let rect = [-16.0, 0.0, 32.0, 80.0];
    let open = painted(kind, rect, 1.0, false, false, false);
    let q = painted(kind, rect, 1.0, false, true, false);
    assert_edges(edges(&q), [edges(&open)[0], 20.0, edges(&open)[2], 100.0]);

    let tiny = [0.0, 20.0, 3.0, 40.0];
    assert_eq!(
        painted(kind, tiny, 1.0, false, true, false).rect,
        painted(kind, tiny, 1.0, false, false, false).rect
    );
}

#[test]
fn focus_ring_clip_rounded_corner_reduces_the_ring_radius() {
    let q = painted(
        Ring::Explicit,
        [0.0, 0.0, 96.0, 80.0],
        1.0,
        false,
        true,
        true,
    );
    assert_edges(edges(&q), [20.0, 20.0, 116.0, 100.0]);
    assert_eq!(q.radii, [8.0; 4]);
}

#[test]
fn focus_ring_clip_uses_the_clip_on_an_isolating_layer() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        col().padding(20.0).child(
            col().size(96.0, 80.0).clip_soft(0.0).child(
                col().layer_isolated(true).size(80.0, 60.0).child(
                    el().key("target")
                        .size(40.0, 40.0)
                        .focusable(true)
                        .focus_ring(2.0, 1.0, Color::WHITE),
                ),
            ),
        )
    }
    let mut rt = Runtime::new((), view, (160.0, 140.0), Env::new(true, 1.0));
    rt.frame(0.0);
    focus(&mut rt, "target", true);
    assert_edges(edges(ring(&rt)), [20.0, 20.0, 63.0, 63.0]);
}

fn scroll_y<S: 'static>(rt: &mut Runtime<S>, y: f64) {
    let id = rt
        .core()
        .tree
        .iter_nodes()
        .find(|n| n.key.as_deref() == Some("port"))
        .unwrap()
        .id;
    rt.core_mut().scroll.scrolls.get_mut(&id).unwrap().offset = y;
}

#[test]
fn focus_ring_clip_scroll_releases_without_a_jump() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        col().padding(20.0).child(
            col()
                .key("port")
                .size(96.0, 80.0)
                .pixel_snap(false)
                .scroll(ScrollSpec::default())
                .child(el().h(8.0).shrink_by(0.0))
                .child(
                    el().key("target")
                        .size(40.0, 40.0)
                        .shrink_by(0.0)
                        .radius(8.0)
                        .fill(Color::BLACK)
                        .focusable(true)
                        .focus_ring(4.0, 1.0, Color::WHITE),
                )
                .child(el().h(160.0).shrink_by(0.0)),
        )
    }
    with_spatial_nodes_enabled(true, || {
        for scale in [1.25, 1.5] {
            let mut rt = Runtime::new((), view, (160.0, 140.0), Env::new(true, scale));
            rt.set_paint_keep_strict(true);
            rt.frame(0.0);
            focus(&mut rt, "target", true);
            assert!(
                rt.spatial_nodes().is_empty(),
                "the port cannot use pose-only scrolling for a fitted ring"
            );
            let mut last = None::<(f32, f32)>;
            let mut saw_release = false;
            for step in 0..=96 {
                scroll_y(&mut rt, f64::from(step) / 8.0);
                rt.frame(1.0 / 60.0);
                let q = ring(&rt);
                let top = q.rect[1] - q.clip[1];
                let control = rt
                    .instances()
                    .iter()
                    .find(|q| q.kind() == Some(Kind::Rect) && q.fill == Color::BLACK.premul(1.0))
                    .unwrap();
                let control_top = control.rect[1] - q.clip[1];
                assert_eq!(
                    q.rect[0], q.clip[0],
                    "the flush left stays whole while scrolling vertically"
                );
                if (-q.params[0]..0.0).contains(&control_top) {
                    saw_release |= top < 0.0 && top + q.params[0] > 0.0;
                }
                if let Some((prev_top, prev_control)) = last {
                    let control_step = (control_top - prev_control).abs();
                    assert!(
                        (top - prev_top).abs() <= 3.0 * control_step + 0.001,
                        "scale {scale}, step {step}: ring moved {prev_top} → {top} while control moved {prev_control} → {control_top}"
                    );
                }
                last = Some((top, control_top));
            }
            assert!(
                saw_release,
                "the top stroke must be partly visible during release at scale {scale}"
            );
        }
    });
}

#[test]
fn focus_ring_clip_does_not_disable_unrelated_fast_scroll() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        col()
            .child(
                el().key("outside")
                    .size(120.0, 32.0)
                    .role("textbox")
                    .focusable(true)
                    .focus_ring(2.0, 1.0, Color::WHITE),
            )
            .child(
                col()
                    .key("port")
                    .size(120.0, 100.0)
                    .scroll(ScrollSpec::default())
                    .child(
                        el().key("inside")
                            .size(120.0, 32.0)
                            .shrink_by(0.0)
                            .role("textbox")
                            .focusable(true)
                            .no_focus_ring(),
                    )
                    .children(
                        (0..20).map(|_| el().size(120.0, 24.0).shrink_by(0.0).fill(Color::BLACK)),
                    ),
            )
    }
    with_spatial_nodes_enabled(true, || {
        for (target, count) in [("outside", 1), ("inside", 0)] {
            let mut rt = Runtime::new((), view, (160.0, 160.0), Env::new(true, 1.0));
            rt.frame(0.0);
            focus(&mut rt, target, true);
            for _ in 0..8 {
                rt.frame(1.0 / 60.0);
            }
            assert_eq!(ring_instances(&rt).count(), count);
            assert!(
                rt.core().paint.spatial.pure_scroll_stamp.is_some(),
                "{target}: scroll should be eligible"
            );
            let before = rt.core().paint.spatial.fast_scroll_hits;
            scroll_y(&mut rt, 12.0);
            rt.frame(1.0 / 60.0);
            assert_eq!(
                rt.core().paint.spatial.fast_scroll_hits,
                before + 1,
                "{target}: pure scroll should be used"
            );
        }
    });
}
