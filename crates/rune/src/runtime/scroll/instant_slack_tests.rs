use super::*;
use crate::{col, el};
use std::borrow::Cow;

/// Where the dock scene sets its motion policy.
#[derive(Clone, Copy)]
enum Motion {
    /// Neither element changes the motion policy.
    Default,
    /// The viewport inherits the root's instant policy.
    InstantRoot,
    /// The viewport opts back into motion under an instant root.
    AnimatedViewport,
    /// The viewport sets its own instant policy.
    InstantViewport,
}

/// A pinned list above a dock that changes height.
struct Docked {
    /// The dock's height in points.
    height: f32,
    /// Which elements override motion.
    motion: Motion,
    /// Whether the list uses a virtual growth stack instead of a plain column.
    virtualized: bool,
    /// Whether to mark the deliberate dock and viewport size steps in the motion audit.
    audit_step: bool,
}

/// A dock below a pinned list; neither the row count nor the row sizes change.
fn view(s: &Docked, _: &mut Cx<Docked>) -> El {
    let row = || el().w_full().h(48.0).fill(Color::WHITE);
    let rows = if s.virtualized {
        col().w_full().growth(GrowthSpec::default()).virtual_rows(
            100,
            48.0,
            |_: &Docked, i| Cow::Owned(format!("r{i}")),
            move |_: &Docked, _| row(),
        )
    } else {
        col()
            .w_full()
            .children((0..100).map(|i| row().key(format!("r{i}"))))
    };
    let viewport = col()
        .key("scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: true })
        .child(rows);
    let viewport = match s.motion {
        Motion::AnimatedViewport => viewport.animated_changes(),
        Motion::InstantViewport => viewport.instant_changes(),
        _ => viewport,
    };
    let root = col().w_full().h_full();
    let root = match s.motion {
        Motion::InstantRoot | Motion::AnimatedViewport => root.instant_changes(),
        _ => root,
    };
    let dock = el().key("dock").w_full().h(s.height);
    if s.audit_step {
        root.child(viewport.motion_intent(crate::MotionIntent::STEP))
            .child(dock.motion_intent(crate::MotionIntent::STEP))
    } else {
        root.child(viewport).child(dock)
    }
}

/// The viewport starts at the end with the dock at 24 points.
fn docked(motion: Motion, virtualized: bool) -> Runtime<Docked> {
    let state = Docked {
        height: 24.0,
        motion,
        virtualized,
        audit_step: false,
    };
    let mut rt = Runtime::new(state, view, (200.0, 600.0), Env::new(true, 2.0));
    // The dock changes without an input or a motion request, so its own height lands.
    rt.motion.motion_needs_cause = true;
    rt.frame(0.0);
    rt.frame(1.0 / 120.0);
    rt
}

/// Changes the dock's height, then presents the commit's first frame.
fn resize_dock(rt: &mut Runtime<Docked>, height: f32) {
    rt.update(|s, _| s.height = height);
    rt.frame(1.0 / 120.0);
}

/// The stick-to-bottom viewport's state.
fn scroll_state(rt: &Runtime<Docked>) -> &ScrollState {
    let i = rt.scroll_viewport("scroll").unwrap();
    &rt.scroll.scrolls[&rt.tree.nodes[i].id]
}

/// The viewport and last row's presented bottom edges, in points.
fn bottoms(rt: &Runtime<Docked>) -> (f32, f32) {
    let elements = rt.elements();
    let bottom = |key| {
        let r = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap()
            .rect;
        r[1] + r[3]
    };
    (bottom("scroll"), bottom("r99"))
}

/// The gap between the last row's bottom and the list viewport's.
fn slack_gap(rt: &Runtime<Docked>) -> f32 {
    let (viewport, content) = bottoms(rt);
    viewport - content
}

/// The last row is flush within half a device pixel at 2x, and no slack remains.
fn assert_landed(rt: &Runtime<Docked>, expected_bottom: f32) {
    let (viewport, content) = bottoms(rt);
    let gap = slack_gap(rt);
    assert_eq!(
        viewport, expected_bottom,
        "the viewport reached its new bottom"
    );
    assert!(
        gap.abs() <= 0.25,
        "presented gap {gap} pt: content bottom {content}, viewport bottom {viewport}"
    );
    let st = scroll_state(rt);
    assert!(st.pinned());
    assert_eq!(st.slack.height(), 0.0);
}

/// An instant viewport stays flush with its last row on the frame its dock opens.
#[test]
fn inherited_instant_changes_lands_shrinking_viewport_slack() {
    let mut rt = docked(Motion::InstantRoot, true);
    assert_eq!(bottoms(&rt), (576.0, 576.0));
    resize_dock(&mut rt, 41.0);
    assert_landed(&rt, 559.0);
}

/// An animated viewport clips the tail at first, then brings it up to the new bottom.
fn assert_borrows_and_closes_slack(motion: Motion) {
    let mut rt = docked(motion, true);
    assert_eq!(bottoms(&rt), (576.0, 576.0));
    resize_dock(&mut rt, 41.0);
    assert_eq!(bottoms(&rt).0, 559.0);
    let borrowed = scroll_state(&rt).slack.height();
    assert!(
        borrowed < -0.25,
        "the shrinking viewport still borrows slack: {borrowed} pt"
    );
    let first_gap = slack_gap(&rt);
    assert!(
        first_gap < -0.25,
        "the last row extends past the viewport: {first_gap} pt"
    );
    rt.frame(1.0 / 120.0);
    let second_gap = slack_gap(&rt);
    assert!(
        first_gap < second_gap && second_gap < -0.25,
        "slack closes over frames: {first_gap} -> {second_gap} pt"
    );
    for _ in 0..120 {
        assert!(scroll_state(&rt).pinned());
        rt.frame(1.0 / 120.0);
    }
    assert_landed(&rt, 559.0);
}

/// Without a motion override the pinned list still borrows slack as it shrinks.
#[test]
fn a_shrinking_viewport_still_borrows_slack_without_instant_changes() {
    assert_borrows_and_closes_slack(Motion::Default);
}

/// A viewport can opt out of an ancestor's instant policy and keep borrowing slack.
#[test]
fn animated_changes_on_the_viewport_restores_slack() {
    assert_borrows_and_closes_slack(Motion::AnimatedViewport);
}

/// The viewport's own instant policy is enough to land its slack.
#[test]
fn instant_changes_on_the_viewport_lands_slack() {
    let mut rt = docked(Motion::InstantViewport, true);
    resize_dock(&mut rt, 41.0);
    assert_landed(&rt, 559.0);
}

/// Closing the dock also keeps the last row on the viewport's edge in the first frame.
#[test]
fn inherited_instant_changes_lands_growing_viewport_slack() {
    let mut rt = docked(Motion::InstantRoot, true);
    resize_dock(&mut rt, 41.0);
    assert_landed(&rt, 559.0);
    resize_dock(&mut rt, 24.0);
    assert_landed(&rt, 576.0);
}

/// Resizing under a detached reader leaves the visible rows in place.
#[test]
fn an_instant_viewport_shrinking_does_not_move_a_reader() {
    let mut rt = docked(Motion::InstantRoot, true);
    rt.update(|_, tx| tx.scroll_to_y("scroll", 1000.0));
    rt.frame(1.0 / 120.0);
    assert!(!scroll_state(&rt).pinned());
    let shown_rows = |rt: &Runtime<Docked>| {
        rt.elements()
            .into_iter()
            .filter(|e| {
                e.key.as_deref().is_some_and(|k| k.starts_with('r'))
                    && e.rect[1] >= 0.0
                    && e.rect[1] + e.rect[3] <= 559.0
            })
            .map(|e| (e.key, e.rect))
            .collect::<Vec<_>>()
    };
    let before = shown_rows(&rt);
    assert!(
        !before.is_empty(),
        "there are rows in the part of the viewport that stays visible"
    );
    resize_dock(&mut rt, 41.0);
    assert_eq!(shown_rows(&rt), before);
    assert!(!scroll_state(&rt).pinned());
    assert_eq!(scroll_state(&rt).slack.height(), 0.0);
}

/// A plain column already has no slack to land, with or without an instant root.
#[test]
fn a_plain_column_keeps_its_bottom_without_slack() {
    for motion in [Motion::Default, Motion::InstantRoot] {
        let mut rt = docked(motion, false);
        resize_dock(&mut rt, 41.0);
        assert_landed(&rt, 559.0);
    }
}

/// Landing the slack schedules no wake and leaves no commit or layout work behind.
#[test]
fn an_instant_viewport_idles_after_its_resize() {
    let mut rt = docked(Motion::InstantRoot, true);
    resize_dock(&mut rt, 41.0);
    assert_eq!(rt.wake_deadline(), None);
    assert!(!rt.animating);
    let commits = rt.stats.commits;
    assert!(rt.stats.layout_nodes > 0, "the resize did layout work");
    rt.stats.layout_nodes = 0;
    for _ in 0..4 {
        assert!(!rt.frame(1.0 / 120.0));
        assert_eq!(rt.wake_deadline(), None);
        assert_eq!(rt.stats.commits, commits);
        assert_eq!(rt.stats.layout_nodes, 0);
    }
}

/// A commit that changes the policy lands already borrowed slack without a clock step.
#[test]
fn enabling_instant_changes_lands_existing_slack_on_a_zero_time_frame() {
    let mut rt = docked(Motion::Default, true);
    resize_dock(&mut rt, 41.0);
    assert!(scroll_state(&rt).slack.height() < -0.25);
    rt.update(|s, _| s.motion = Motion::InstantRoot);
    rt.frame(0.0);
    assert_landed(&rt, 559.0);
}

/// Records the dock opening and verifies that the instant viewport stays quiet afterward.
#[test]
fn motion_gate_instant_viewport_slack() {
    use crate::motion_gate::{Run, gate_rows};

    gate_rows(
        vec![(
            "scroll/instant-viewport".into(),
            Box::new(|| {
                let mut rt = docked(Motion::InstantRoot, true);
                rt.update(|s, _| s.audit_step = true);
                let mut run = Run::new(rt, 120.0);
                run.step();
                run.rt.update(|s, _| s.height = 41.0);
                run.step();
                assert_landed(&run.rt, 559.0);
                run.quiet();
                run.play(0.2);
                run.rec
            }),
        )],
        &[],
    );
}
