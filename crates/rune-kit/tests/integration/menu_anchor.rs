use rune::{Cx, El, Env, HasPopup, Key, Runtime, col};
use rune_kit::{Button, Kit, Menu, MenuItem, Placement, root};

use super::support::{find, find_key, press, tick};

const GUTTER: f32 = 9.0;

#[derive(Default)]
struct State {
    open: bool,
    near_bottom: bool,
    split: bool,
    return_elsewhere: bool,
    picks: usize,
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let k = Kit::neutral(true);
    let mut layer = Vec::new();
    let mut menu = Menu::new("sort")
        .anchor("sort-button")
        .placement(Placement::BottomEnd)
        .gutter(GUTTER)
        .item(MenuItem::new("Name").key("by-name").on_select(|s: &mut State| {
            s.picks += 1;
            s.open = false;
        }))
        .open(s.open)
        .on_close(|s: &mut State| s.open = false);
    if s.return_elsewhere {
        menu = menu.focus_return("other");
    }
    let placeholder = if s.split {
        menu.build_overlay(&k, &mut layer);
        Menu::new("sort").anchor("sort-button").build_trigger(&k)
    } else {
        menu.build(&k, &mut layer)
    };
    let button = Button::new("Sort")
        .build(&k)
        .key("sort-button")
        .absolute(70.0, if s.near_bottom { 256.0 } else { 60.0 })
        .size(192.0, 30.0)
        .expanded(s.open)
        .has_popup(HasPopup::Menu)
        .controls("sort-menu");
    root(
        col().w_full().h_full().child(Button::new("Other").build(&k).key("other")).child(button).child(placeholder),
        layer,
    )
}

fn mount(state: State) -> Runtime<State> {
    let mut rt = Runtime::new(state, view, (400.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn open(rt: &mut Runtime<State>) {
    rt.update(|s, _| s.open = true);
    tick(rt);
    assert!(find(rt, "by-name").focused, "the open menu holds focus");
}

#[test]
fn keyed_menu_uses_placement_and_gutter_and_flips_at_the_window_edge() {
    for (near_bottom, split) in [(false, false), (true, false), (false, true), (true, true)] {
        let rt = mount(State { near_bottom, split, open: true, ..State::default() });
        let [ax, ay, aw, ah] = find(&rt, "sort-button").target;
        let [mx, my, mw, mh] = find(&rt, "sort-menu").target;
        assert_eq!(mx + mw, ax + aw, "BottomEnd aligns the right edges");
        if near_bottom {
            assert_eq!(my + mh, ay - GUTTER, "the menu flips above the anchor");
        } else {
            assert_eq!(my, ay + ah + GUTTER, "the menu opens below the anchor");
        }
        assert!(find_key(&rt, "sort-trigger").is_none());
    }
}

#[test]
fn keyed_menu_returns_focus_to_the_anchor_on_escape_and_pick() {
    let mut rt = mount(State::default());
    rt.update(|_, tx| tx.focus("other", true));
    tick(&mut rt);
    assert!(find(&rt, "other").focused);

    open(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(!rt.state.open);
    assert_eq!(rt.state.picks, 0);
    assert!(find(&rt, "sort-button").focused);

    rt.update(|_, tx| tx.focus("other", true));
    tick(&mut rt);
    assert!(find(&rt, "other").focused);
    open(&mut rt);
    let (x, y) = rt.find("by-name").expect("menu item center");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    tick(&mut rt);
    assert!(!rt.state.open);
    assert_eq!(rt.state.picks, 1);
    assert!(find(&rt, "sort-button").focused);
}

#[test]
fn keyed_menu_respects_an_explicit_focus_return() {
    let mut rt = mount(State { return_elsewhere: true, ..State::default() });
    rt.update(|_, tx| tx.focus("sort-button", true));
    tick(&mut rt);
    assert!(find(&rt, "sort-button").focused);

    open(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(!rt.state.open);
    assert!(find(&rt, "other").focused);
}
