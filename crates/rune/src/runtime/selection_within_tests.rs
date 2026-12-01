//! `El::selection_color_within`: the selectable texts and text fields under an element take its
//! highlight unless they set their own; the nearest ancestor's wins, it reaches memos when it
//! changes, and texts outside it keep the default.
use super::*;
use crate::el::DEFAULT_SELECTION;
use crate::render::KIND_RECT;
use crate::{Color, Cx, El, Env, TextEdit, TextStyle, col, memo, text, text_input};

const GREEN: Color = Color { r: 0.0, g: 1.0, b: 0.0, a: 0.4 };
const RED: Color = Color { r: 1.0, g: 0.0, b: 0.0, a: 0.4 };
const BLUE: Color = Color { r: 0.0, g: 0.0, b: 1.0, a: 0.4 };

fn style() -> TextStyle { TextStyle::new(14.0, 400.0).lh(20.0) }

fn t(content: &str, key: &str) -> El {
    text(content.to_owned()).key(key.to_owned()).font(style()).w(200.0).selectable(true)
}

fn runtime<S: 'static>(state: S, view: fn(&S, &mut Cx<S>) -> El) -> Runtime<S> {
    let mut rt = Runtime::new(state, view, (300.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn node<'a, S: 'static>(rt: &'a Runtime<S>, key: &str) -> &'a Node {
    rt.tree.walk_nodes().map(|(_, node)| node).find(|n| n.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

/// The highlight `key`'s text would draw its selection in.
fn text_highlight<S: 'static>(rt: &Runtime<S>, key: &str) -> Color {
    node(rt, key).text().expect("a text").cold.selection
}

/// Selects all of `key` and says whether a highlight rect painted in `color`.
fn paints_selection_in<S: 'static>(rt: &mut Runtime<S>, key: &str, color: Color) -> bool {
    let key = key.to_owned();
    rt.update(move |_, tx| tx.select_all_text(&key));
    rt.frame(0.0);
    assert!(rt.selected_text().is_some(), "the text should be selected");
    let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.02);
    rt.instances().iter().any(|q| {
        q.params[1] == KIND_RECT && q.rect[2] > 0.0 && (near(q.fill, color.premul(1.0)) || near(q.fill, color.premul_srgb(1.0)))
    })
}

fn nested(_: &(), _: &mut Cx<()>) -> El {
    col().key("root").size(300.0, 300.0).selection_color_within(GREEN)
        .child(col().padding(10.0).child(t("nested words", "inner")))
}

#[test]
fn a_subtree_colours_a_nested_texts_selection() {
    let mut rt = runtime((), nested);
    assert_eq!(text_highlight(&rt, "inner"), GREEN);
    assert!(paints_selection_in(&mut rt, "inner", GREEN), "the nested text's selection paints in the subtree's colour");
}

fn own_colour(_: &(), _: &mut Cx<()>) -> El {
    col().key("root").size(300.0, 300.0).selection_color_within(GREEN)
        .child(col().child(t("own colour", "own").selection_color(RED)))
        .child(col().child(t("set by caret", "caret").caret(BLUE, BLUE)))
}

#[test]
fn a_texts_own_colour_wins() {
    let mut rt = runtime((), own_colour);
    assert_eq!(text_highlight(&rt, "own"), RED);
    assert_eq!(text_highlight(&rt, "caret"), BLUE);
    assert!(paints_selection_in(&mut rt, "own", RED));
    assert!(!paints_selection_in(&mut rt, "own", GREEN), "the subtree's colour doesn't paint over the text's own");
}

fn plain(_: &(), _: &mut Cx<()>) -> El {
    col().key("root").size(300.0, 300.0).child(col().child(t("plain words", "plain")))
}

#[test]
fn without_a_colour_anywhere_the_default_stays() {
    let mut rt = runtime((), plain);
    assert_eq!(text_highlight(&rt, "plain"), DEFAULT_SELECTION);
    assert!(paints_selection_in(&mut rt, "plain", DEFAULT_SELECTION));
}

fn beside(_: &(), _: &mut Cx<()>) -> El {
    col().key("root").size(300.0, 300.0)
        .child(col().selection_color_within(GREEN).child(t("inside", "inside")))
        .child(t("outside", "outside"))
}

#[test]
fn a_text_outside_the_subtree_is_unaffected() {
    let mut rt = runtime((), beside);
    assert_eq!(text_highlight(&rt, "inside"), GREEN);
    assert_eq!(text_highlight(&rt, "outside"), DEFAULT_SELECTION);
    assert!(paints_selection_in(&mut rt, "outside", DEFAULT_SELECTION));
    assert!(!paints_selection_in(&mut rt, "outside", GREEN));
}

fn layered(_: &(), _: &mut Cx<()>) -> El {
    col().key("root").size(300.0, 300.0).selection_color_within(GREEN)
        .child(col().selection_color_within(RED).child(t("nearer", "nearer")))
        .child(t("farther", "farther"))
}

#[test]
fn the_nearest_ancestors_colour_wins() {
    let rt = runtime((), layered);
    assert_eq!(text_highlight(&rt, "nearer"), RED);
    assert_eq!(text_highlight(&rt, "farther"), GREEN);
}

struct Fields {
    edit: TextEdit,
    within: Option<Color>,
}

fn fields(s: &Fields, _: &mut Cx<Fields>) -> El {
    let root = col().key("root").size(300.0, 300.0)
        .child(text_input(&s.edit, style()).key("bare").w(200.0))
        .child(text_input(&s.edit, style()).key("inked").w(200.0).color(Color::BLACK))
        .child(text_input(&s.edit, style()).key("own").w(200.0).selection_color(RED));
    match s.within {
        Some(c) => root.selection_color_within(c),
        None => root,
    }
}

fn field_highlight(rt: &Runtime<Fields>, key: &str) -> Color {
    node(rt, key).input.as_ref().expect("a field").selection
}

#[test]
fn text_fields_without_their_own_highlight_take_the_subtrees() {
    let rt = runtime(Fields { edit: TextEdit::new("field"), within: None }, fields);
    assert_eq!(field_highlight(&rt, "bare"), DEFAULT_SELECTION);
    assert_eq!(field_highlight(&rt, "inked"), Color::BLACK.alpha(0.2));
    assert_eq!(field_highlight(&rt, "own"), RED);

    let rt = runtime(Fields { edit: TextEdit::new("field"), within: Some(GREEN) }, fields);
    assert_eq!(field_highlight(&rt, "bare"), GREEN);
    assert_eq!(field_highlight(&rt, "inked"), GREEN, "the subtree's colour beats one derived from the text colour");
    assert_eq!(field_highlight(&rt, "own"), RED);
}

struct Memo {
    within: Color,
}

fn memoized(s: &Memo, _: &mut Cx<Memo>) -> El {
    col().key("root").size(300.0, 300.0).selection_color_within(s.within)
        .child(memo("m", 0u8, || col().child(t("memo body", "mb"))))
}

#[test]
fn a_changed_colour_reaches_a_memos_texts() {
    let mut rt = runtime(Memo { within: GREEN }, memoized);
    assert_eq!(text_highlight(&rt, "mb"), GREEN);
    rt.update(|s, _| s.within = RED);
    rt.frame(0.0);
    assert_eq!(text_highlight(&rt, "mb"), RED, "a memo flattened under the old colour isn't reused");
}
