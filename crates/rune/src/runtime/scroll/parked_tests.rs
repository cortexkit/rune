//! `Tx::keep_scrolls`: a workspace gives way to another page and comes back where it was.
use super::*;
use crate::runtime::commit::parked_virtuals::RECENT_VIRTUALS_CAP;
use crate::{Cx, El, Env, GrowthSpec, Runtime, ScrollSpec, Tx, col, el, row};

const STEP: f64 = 1.0 / 60.0;
/// What the lists are told their rows measure. None does.
const ESTIMATE: f32 = 40.0;

struct App {
    away: bool,
    rows: usize,
    lists: usize,
    tall: Option<usize>,
}

impl Default for App {
    fn default() -> Self { App { away: false, rows: 200, lists: 0, tall: None } }
}

fn size(i: usize) -> f32 { [24.0, 60.0, 36.0, 88.0, 48.0][i % 5] }

fn blocks() -> impl Iterator<Item = El> { (0..30).map(|i| el().key(format!("b{i}")).size(40.0, 40.0)) }

fn rows(count: usize, prefix: &'static str) -> El {
    col().w_full().growth(GrowthSpec::default()).virtual_rows(
        count,
        ESTIMATE,
        move |_: &App, i| format!("{prefix}{i}").into(),
        |s: &App, i| el().w_full().h(if s.tall == Some(i) { 1500.0 } else { size(i) }),
    )
}

fn work(s: &App) -> El {
    let up = ScrollSpec { stick_bottom: false };
    let area = |key: &str| col().key(key.to_owned()).size(100.0, 200.0);
    let cells = row().key("cells").h_full().virtual_cols(
        200,
        ESTIMATE,
        |_: &App, i| format!("c{i}").into(),
        |_: &App, i| el().size(size(i), 200.0),
    );
    let tiles = col().key("tiles").w_full().virtual_grid(
        400,
        (40.0, ESTIMATE),
        |_: &App, i| format!("t{i}").into(),
        |_: &App, i| el().w_full().h(size(i / 2)),
    );
    row().key("work").w_full().h_full().children([
        area("plain").scroll(up).children(blocks()),
        row().key("strip").size(100.0, 200.0).scroll_x().child(row().key("blocks").children(blocks())),
        area("list").scroll(up).children([el().key("head").w_full().h(70.0), rows(s.rows, "r").key("rows")]),
        row().key("wide").size(100.0, 200.0).scroll_x().child(cells),
        area("grid").scroll(up).child(tiles),
        area("chat").scroll(ScrollSpec { stick_bottom: true }).child(rows(s.rows, "m").key("said")),
    ]).children((0..s.lists).map(|i| area(&format!("many{i}")).scroll(up).child(rows(200, "n").key("rows"))))
}

fn view(s: &App, _: &mut Cx<App>) -> El {
    let page = if s.away {
        let notice = col().key("notice").size(200.0, 200.0).scroll(ScrollSpec { stick_bottom: false });
        col().key("lost").w_full().h_full().child(notice.child(rows(200, "x").key("rows")))
    } else {
        work(s)
    };
    col().key("root").w_full().h_full().child(page)
}

fn runtime(s: App) -> Runtime<App> {
    let mut rt = Runtime::new(s, view, (1200.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..600 {
        if !rt.frame(STEP) { return; }
    }
    panic!("the window never came to rest");
}

fn request(rt: &mut Runtime<App>, ask: impl FnOnce(&mut Tx)) {
    rt.update(|_, tx| ask(tx));
    rt.frame(STEP);
    settle(rt);
}

fn node(rt: &Runtime<App>, key: &str) -> usize {
    rt.tree.nodes.iter().position(|n| n.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn state<'a>(rt: &'a Runtime<App>, key: &str) -> &'a ScrollState { &rt.scroll.scrolls[&rt.tree.nodes[node(rt, key)].id] }

/// The row at the leading edge of area `key`, and where its layout has it from there.
fn top(rt: &Runtime<App>, key: &str) -> (String, f64) {
    let area = node(rt, key);
    let horizontal = rt.tree.nodes[area].scroll_axes.x();
    let axis = usize::from(!horizontal);
    let at = if horizontal { state(rt, key).x.offset } else { state(rt, key).offset };
    let edge = f64::from(rt.tree.nodes[area].target[axis]) + at;
    rt.tree.nodes.iter().enumerate()
        .filter(|(i, n)| {
            let list = n.parent().filter(|&p| rt.tree.nodes[p].virtual_list());
            *i > area && list.is_some_and(|p| std::iter::successors(Some(p), |&p| rt.tree.nodes[p].parent()).any(|p| p == area))
                // Of a row and one inside it, the inner one.
                && !rt.tree.nodes[i + 1..].iter().take_while(|m| m.parent() >= Some(*i)).any(|m| m.virtual_list())
        })
        .map(|(_, n)| (n.key.as_deref().unwrap().to_owned(), f64::from(n.target[axis]) - edge, f64::from(n.target[axis + 2]) - edge))
        .filter(|&(_, _, end)| end > 0.001)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(row, start, _)| (row, start))
        .unwrap_or_else(|| panic!("{key} shows no row"))
}

fn assert_top(rt: &Runtime<App>, key: &str, was: &(String, f64), when: &str) {
    let now = top(rt, key);
    assert!(now.0 == was.0 && (now.1 - was.1).abs() < 0.01, "{key} {when}: {now:?}, was {was:?}");
}

/// Whether the workspace's area `key` is parked.
fn parked(rt: &Runtime<App>, key: &str) -> bool {
    rt.tree.path_ids.get(format!("root/work/{key}").as_str()).is_some_and(|&id| rt.scroll.parked.contains(id))
}

fn leave(rt: &mut Runtime<App>, instant: bool) {
    rt.update(|s, tx| {
        s.away = true;
        tx.keep_scrolls(true);
        if instant { tx.instant(); }
    });
    rt.frame(STEP);
    settle(rt);
    assert!(!rt.tree.nodes.iter().any(|n| n.key.as_deref() == Some("work")), "the workspace is gone");
    request(rt, |tx| tx.scroll_to_instant("notice", 0.0, 300.0));
}

fn come_back(rt: &mut Runtime<App>, instant: bool) {
    rt.update(|s, tx| {
        s.away = false;
        tx.keep_scrolls(false);
        if instant { tx.instant(); }
    });
    rt.frame(STEP);
}

const LISTS: [&str; 3] = ["list", "wide", "grid"];

fn scroll_everything(rt: &mut Runtime<App>) {
    request(rt, |tx| {
        tx.scroll_to_instant("plain", 0.0, 487.0);
        tx.scroll_to_instant("strip", 333.0, 0.0);
        tx.scroll_to_instant("list", 0.0, 3011.0);
        tx.scroll_to_instant("wide", 2507.0, 0.0);
        tx.scroll_to_instant("grid", 0.0, 1509.0);
    });
}

#[test]
fn a_workspace_comes_back_where_it_was() {
    for instant in [true, false] {
        for rest in [false, true] {
            let mut rt = runtime(App::default());
            scroll_everything(&mut rt);
            let tops = LISTS.map(|key| top(&rt, key));
            assert!(tops.iter().all(|(row, _)| row[1..].parse::<usize>().unwrap() > 30), "halfway: {tops:?}");

            leave(&mut rt, instant);
            // At rest the window gives the parked rows' heights back, so they are estimates again.
            if rest { rt.rest(); }
            assert_eq!(rt.commit.recent_virtuals.len() == 0, rest);
            for _ in 0..5 { rt.frame(STEP); }

            come_back(&mut rt, instant);
            for when in ["in the first frame", "at rest"] {
                assert_eq!(state(&rt, "plain").offset, 487.0, "{when}");
                assert_eq!(state(&rt, "strip").x.offset, 333.0, "{when}");
                for (key, was) in LISTS.iter().zip(&tops) { assert_top(&rt, key, was, when); }
                settle(&mut rt);
            }
            assert_eq!(rt.scroll.parked.len(), 0);
        }
    }
}

/// With every row above measured, a list has the very offset back too.
#[test]
fn a_list_read_from_its_start_has_the_same_offset_back() {
    let mut rt = runtime(App::default());
    for _ in 0..30 { request(&mut rt, |tx| tx.scroll_by("list", 0.0, 90.0)); }
    let (offset, was) = (state(&rt, "list").offset, top(&rt, "list"));
    leave(&mut rt, true);
    come_back(&mut rt, true);
    assert_eq!(state(&rt, "list").offset, offset);
    assert_top(&rt, "list", &was, "back");
}

#[test]
fn more_lists_than_keep_their_heights_show_their_rows_again() {
    let many = RECENT_VIRTUALS_CAP + 6;
    let mut rt = runtime(App { lists: many, ..App::default() });
    let keys: Vec<String> = (0..many).map(|i| format!("many{i}")).collect();
    request(&mut rt, |tx| {
        for (i, key) in keys.iter().enumerate() { tx.scroll_to_instant(key.clone(), 0.0, 1003.0 + 211.0 * i as f32); }
    });
    let tops: Vec<_> = keys.iter().map(|key| top(&rt, key)).collect();
    leave(&mut rt, true);
    assert!(rt.commit.recent_virtuals.len() <= RECENT_VIRTUALS_CAP);
    come_back(&mut rt, true);
    for (key, was) in keys.iter().zip(&tops) { assert_top(&rt, key, was, "back"); }
}

#[test]
fn a_place_deep_in_a_tall_row_is_back() {
    let mut rt = runtime(App { tall: Some(90), ..App::default() });
    request(&mut rt, |tx| tx.scroll_key_to("list/rows/r90", 0.0));
    request(&mut rt, |tx| tx.scroll_by("list", 0.0, 1100.0));
    let was = top(&rt, "list");
    assert!(was.0 == "r90" && was.1 < -1000.0, "{was:?}");
    leave(&mut rt, true);
    rt.rest();
    come_back(&mut rt, true);
    assert_top(&rt, "list", &was, "in the first frame");
    settle(&mut rt);
    assert_top(&rt, "list", &was, "at rest");
}

#[test]
fn rows_that_came_or_left_above_meanwhile_dont_move_the_reader() {
    fn view(s: &(bool, usize), _: &mut Cx<(bool, usize)>) -> El {
        let list = col().key("list").size(100.0, 200.0).scroll(ScrollSpec { stick_bottom: false }).child(
            col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(
                200,
                ESTIMATE,
                |s: &(bool, usize), i| format!("r{}", i + s.1).into(),
                |s: &(bool, usize), i| el().w_full().h(size(i + s.1)),
            ),
        );
        col().key("root").w_full().h_full().child(if s.0 { el().key("lost") } else { list })
    }
    let at = |rt: &Runtime<(bool, usize)>| {
        let area = rt.tree.nodes.iter().find(|n| n.key.as_deref() == Some("list")).unwrap();
        let row = rt.tree.nodes.iter().find(|n| n.key.as_deref() == Some("r80")).expect("the reader's row");
        f64::from(row.target[1] - area.target[1]) - rt.scroll.scrolls[&area.id].offset
    };
    for rest in [false, true] {
        let mut rt = Runtime::new((false, 50), view, (100.0, 200.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.update(|_, tx| tx.scroll_key_to("r80", -13.0));
        for _ in 0..60 { rt.frame(STEP); }
        assert!((at(&rt) + 13.0).abs() < 0.01);
        rt.update(|s, tx| { s.0 = true; tx.keep_scrolls(true); tx.instant(); });
        rt.frame(STEP);
        if rest { rt.rest(); }
        // The list starts 20 rows earlier now.
        rt.update(|s, tx| { *s = (false, 30); tx.keep_scrolls(false); tx.instant(); });
        rt.frame(STEP);
        assert!((at(&rt) + 13.0).abs() < 0.01, "rest {rest}: r80 at {}", at(&rt));
    }
}

/// A list in a row of another scrolls in the outer one's viewport: the row at its top is the
/// inner list's, and both start over from estimates.
#[test]
fn a_list_inside_a_row_of_another_shows_its_row_again() {
    fn nested(s: &App, _: &mut Cx<App>) -> El {
        let section = |_: &App, i: usize| {
            if i != 6 { return el().w_full().h(size(i)); }
            col().w_full().child(el().key("title").w_full().h(30.0)).child(rows(120, "in").key("inner"))
        };
        let outer = col().key("outer").w_full().growth(GrowthSpec::default())
            .virtual_rows(40, ESTIMATE, |_: &App, i| format!("s{i}").into(), section);
        let area = col().key("list").size(100.0, 200.0).scroll(ScrollSpec { stick_bottom: false }).child(outer);
        col().key("root").w_full().h_full().child(if s.away { el().key("lost") } else { area })
    }
    for rest in [false, true] {
        let mut rt = Runtime::new(App::default(), nested, (100.0, 200.0), Env::new(true, 1.0));
        rt.frame(0.0);
        settle(&mut rt);
        for _ in 0..40 { request(&mut rt, |tx| tx.scroll_by("list", 0.0, 77.0)); }
        let was = top(&rt, "list");
        assert!(was.0.starts_with("in"), "{was:?}");
        rt.update(|s, tx| { s.away = true; tx.keep_scrolls(true); tx.instant(); });
        rt.frame(STEP);
        if rest { rt.rest(); }
        come_back(&mut rt, true);
        assert_top(&rt, "list", &was, if rest { "after a rest" } else { "back" });
        settle(&mut rt);
        assert_top(&rt, "list", &was, "at rest");
    }
}

#[test]
fn an_area_at_its_end_still_follows_it() {
    for rest in [false, true] {
        let mut rt = runtime(App::default());
        assert!(state(&rt, "chat").pinned());
        leave(&mut rt, false);
        if rest { rt.rest(); }
        // Rows arrive while it is away, and more once it is back.
        rt.update(|s, _| s.rows += 7);
        rt.frame(STEP);
        come_back(&mut rt, false);
        for _ in 0..2 {
            settle(&mut rt);
            let (st, last) = (state(&rt, "chat"), format!("m{}", rt.state.rows - 1));
            assert!(st.pinned() && st.offset == st.max && st.max > 1000.0, "{} of {}", st.offset, st.max);
            assert!(rt.tree.nodes.iter().any(|n| n.key.as_deref() == Some(last.as_str())), "its last row shows");
            rt.update(|s, _| s.rows += 5);
            rt.frame(STEP);
        }
    }
}

/// Standing at the end without following it is a position too.
#[test]
fn an_area_let_go_of_its_end_stays_let_go() {
    let mut rt = runtime(App::default());
    request(&mut rt, |tx| tx.release_stick_bottom("chat"));
    let was = top(&rt, "chat");
    leave(&mut rt, true);
    come_back(&mut rt, true);
    settle(&mut rt);
    assert!(!state(&rt, "chat").pinned());
    rt.update(|s, _| s.rows += 5);
    settle(&mut rt);
    assert_top(&rt, "chat", &was, "with rows added below");
}

#[test]
fn turned_off_without_a_return_everything_is_forgotten() {
    let mut rt = runtime(App::default());
    scroll_everything(&mut rt);
    leave(&mut rt, true);
    assert_eq!(rt.scroll.parked.len(), 6);
    assert_eq!(rt.scroll.scrolls.len(), 1, "only the page's own area is stepped");
    rt.rest();
    assert!(rt.tree.path_ids.contains_key("root/work/list"), "its id waits with it");

    request(&mut rt, |tx| tx.keep_scrolls(false));
    assert_eq!(rt.scroll.parked.len(), 0);
    assert_eq!(rt.scroll.scrolls.len(), 1);
    assert!(!rt.tree.path_ids.keys().any(|p| p.as_str().starts_with("root/work")), "no path is kept");

    come_back(&mut rt, true);
    assert_eq!((state(&rt, "plain").offset, state(&rt, "strip").x.offset, state(&rt, "list").offset), (0.0, 0.0, 0.0));
}

#[test]
fn an_element_leaving_with_a_transition_is_parked_once_it_is_gone() {
    let mut rt = runtime(App::default());
    scroll_everything(&mut rt);
    rt.update(|s, tx| { s.away = true; tx.keep_scrolls(true); });
    rt.frame(STEP);
    assert!(rt.tree.nodes.iter().any(|n| n.key.as_deref() == Some("work")), "still leaving");
    assert!(!parked(&rt, "plain"));
    assert_eq!(state(&rt, "plain").offset, 487.0);

    // Back before it is gone, it never left.
    let was = top(&rt, "list");
    rt.update(|s, _| s.away = false);
    settle(&mut rt);
    assert_eq!((parked(&rt, "plain"), state(&rt, "plain").offset), (false, 487.0));
    assert_top(&rt, "list", &was, "never gone");

    leave(&mut rt, false);
    assert!(parked(&rt, "plain") && parked(&rt, "strip") && parked(&rt, "list"));
}

#[test]
fn without_keep_scrolls_a_workspace_starts_over() {
    let mut rt = runtime(App::default());
    scroll_everything(&mut rt);
    rt.update(|s, _| s.away = true);
    settle(&mut rt);
    assert_eq!((rt.scroll.parked.len(), rt.scroll.scrolls.len()), (0, 1));
    rt.update(|s, _| s.away = false);
    settle(&mut rt);
    assert_eq!((state(&rt, "plain").offset, state(&rt, "strip").x.offset), (0.0, 0.0));
    assert_eq!(top(&rt, "list").0, "r0");
    assert!(state(&rt, "chat").pinned());
}

#[test]
fn a_glide_ends_where_the_element_left() {
    let mut rt = runtime(App::default());
    rt.update(|_, tx| {
        tx.scroll_to("list", 0.0, 1200.0);
        tx.scroll_to("strip", 900.0, 0.0);
    });
    for _ in 0..6 { rt.frame(STEP); }
    assert!(state(&rt, "list").glide().is_some() && state(&rt, "strip").x.carried(), "gliding");
    let list = rt.tree.nodes[node(&rt, "list")].id;

    rt.update(|s, tx| { s.away = true; tx.keep_scrolls(true); tx.instant(); });
    rt.frame(STEP);
    let parked = &rt.scroll.parked.left[&list].state;
    assert!(!parked.moving() && parked.offset > 0.0 && parked.offset < 1200.0, "{parked:?}");
    settle(&mut rt);
    for _ in 0..5 { assert!(!rt.frame(STEP), "nothing moves while it is away"); }

    come_back(&mut rt, true);
    let (was, strip) = (top(&rt, "list"), state(&rt, "strip").x.offset);
    assert!(strip > 0.0 && strip < 900.0);
    for _ in 0..30 {
        rt.frame(STEP);
        assert!(!state(&rt, "list").moving() && !state(&rt, "strip").moving());
        assert_top(&rt, "list", &was, "standing still");
        assert_eq!(state(&rt, "strip").x.offset, strip);
    }
}

#[test]
fn a_finger_and_what_it_pulled_past_the_end_dont_come_back() {
    let mut rt = runtime(App::default());
    let id = rt.tree.nodes[node(&rt, "plain")].id;
    let end = state(&rt, "plain").max;
    rt.scroll.scrolls.get_mut(&id).unwrap().offset = end + 40.0;
    *rt.pointer.touch_scroll_mut() = Some(scroll_touch::TouchScroll::Dragging { id, origin: end, horizontal: false });
    leave(&mut rt, true);
    assert!(rt.pointer.touch_scroll().is_none());
    come_back(&mut rt, true);
    assert_eq!(state(&rt, "plain").offset, end);
    settle(&mut rt);
    assert_eq!(state(&rt, "plain").offset, end);
}

#[test]
fn asking_draws_nothing_and_asking_again_changes_nothing() {
    let mut rt = runtime(App::default());
    let ask = |rt: &mut Runtime<App>, on: bool| {
        settle(rt);
        let commits = rt.stats.commits;
        assert!(!rt.update_if(|_, tx| { tx.keep_scrolls(on); false }), "no frame is owed");
        assert!(!rt.frame(STEP));
        assert_eq!(rt.stats.commits, commits);
    };
    ask(&mut rt, false);
    ask(&mut rt, true);
    scroll_everything(&mut rt);
    leave(&mut rt, true);
    ask(&mut rt, true);
    ask(&mut rt, false);
    // On again before any commit: what it kept is still kept.
    ask(&mut rt, true);
    assert_eq!(rt.scroll.parked.len(), 6);
    come_back(&mut rt, true);
    assert_eq!(state(&rt, "plain").offset, 487.0);
    ask(&mut rt, false);
    assert_eq!(state(&rt, "plain").offset, 487.0);
}

#[test]
fn an_area_already_back_keeps_the_position_it_has() {
    let mut rt = runtime(App::default());
    scroll_everything(&mut rt);
    leave(&mut rt, true);
    rt.update(|s, tx| { s.away = false; tx.instant(); });
    rt.frame(STEP);
    assert_eq!(state(&rt, "plain").offset, 0.0, "it starts anew while positions are kept");
    request(&mut rt, |tx| tx.scroll_to_instant("plain", 0.0, 80.0));
    request(&mut rt, |tx| tx.keep_scrolls(false));
    assert_eq!((rt.scroll.parked.len(), state(&rt, "plain").offset), (0, 80.0));
}
