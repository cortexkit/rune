use crate::{Cx, El, Env, Ime, Runtime, TextEdit, TextStyle, Tracked, col, el, region, text, text_input};

#[derive(Clone, Copy)]
enum OnFocus {
    Keep,
    ClearEdit,
    Blur,
    Disable,
    Hide,
    Unmount,
}

struct State {
    plain_edit: TextEdit,
    tracked_edit: Tracked<TextEdit>,
    tracked: bool,
    retained: bool,
    on_focus: OnFocus,
    gains: usize,
    sent: bool,
    disabled: bool,
    hidden: bool,
    mounted: bool,
}

impl State {
    fn edit(&self) -> &TextEdit {
        if self.tracked { &self.tracked_edit } else { &self.plain_edit }
    }

    fn edit_mut(&mut self) -> &mut TextEdit {
        if self.tracked { &mut self.tracked_edit } else { &mut self.plain_edit }
    }
}

fn runtime(tracked: bool, retained: bool, on_focus: OnFocus) -> Runtime<State> {
    fn view(s: &State, _: &mut Cx<State>) -> El {
        let button = el().key("send").role("button").focusable(true).size(80.0, 30.0);
        let mut root = col().children([button, text(if s.sent { "Sent" } else { "Ready" })]);
        if s.mounted {
            let field = || {
                text_input(s.edit(), TextStyle::new(14.0, 400.0))
                    .key("editor").size(180.0, 28.0).on_edit(State::edit_mut)
                    .on_focus_change(|s: &mut State, focused, tx| {
                        if !focused { return; }
                        s.gains += 1;
                        match s.on_focus {
                            OnFocus::Keep => {}
                            OnFocus::ClearEdit => s.edit_mut().focused = false,
                            OnFocus::Blur => tx.blur(),
                            OnFocus::Disable => s.disabled = true,
                            OnFocus::Hide => s.hidden = true,
                            OnFocus::Unmount => s.mounted = false,
                        }
                    })
            };
            let field = if s.retained { region("editor", field) } else { field() };
            root = root.child(col().key("field").disabled(s.disabled).hidden(s.hidden).child(field));
        }
        root
    }

    Runtime::new(
        State {
            plain_edit: TextEdit::new("draft"),
            tracked_edit: Tracked::new(TextEdit::new("draft")),
            tracked, retained, on_focus,
            gains: 0, sent: false, disabled: false, hidden: false, mounted: true,
        },
        view,
        (250.0, 180.0),
        Env::new(false, 1.0),
    )
}

fn focus_editor(rt: &mut Runtime<State>) {
    rt.update(|_, tx| tx.focus("field", true));
    rt.frame(0.0);
}

fn assert_editor_focused(rt: &Runtime<State>, expected: bool) {
    assert_eq!(rt.core().kbd.focus.path().is_some_and(|p| p.ends_with("/editor")), expected);
}

#[test]
fn refocus_settlement_keeps_editor_keyboard_after_sibling_focus() {
    for (tracked, retained) in [(false, true), (true, true), (false, false), (true, false)] {
        let mut rt = runtime(tracked, retained, OnFocus::Keep);
        rt.frame(0.0);
        focus_editor(&mut rt);
        assert_editor_focused(&rt, true);
        rt.update(|s, tx| {
            s.sent = true;
            tx.focus("send", false);
        });
        rt.frame(0.0);
        assert_eq!(rt.focused_key().as_deref(), Some("send"));
        assert_editor_focused(&rt, false);

        focus_editor(&mut rt);
        assert_editor_focused(&rt, true);
        assert!(rt.state.edit().focused);
        assert_eq!(rt.state.gains, 2);

        let generation = rt.core().tree.build_gen;
        rt.frame(0.0);
        assert_eq!(rt.core().tree.build_gen, generation, "settled focus must not rebuild an idle frame");
        rt.ime(Ime::Commit("typed".into()));
        rt.frame(0.0);
        assert!(rt.state.edit().text.contains("typed"));
    }
}

fn assert_focus_revoked_in_settlement(on_focus: OnFocus) {
    let mut rt = runtime(false, true, on_focus);
    rt.frame(0.0);
    focus_editor(&mut rt);
    assert_eq!(rt.state.gains, 1, "the request must first reach the editor");
    assert_editor_focused(&rt, false);
    rt.ime(Ime::Commit("typed".into()));
    rt.frame(0.0);
    assert_eq!(rt.state.edit().text, "draft");
}

#[test]
fn refocus_settlement_respects_app_clearing_edit_focus() {
    assert_focus_revoked_in_settlement(OnFocus::ClearEdit);
}

#[test]
fn refocus_settlement_respects_explicit_blur() {
    assert_focus_revoked_in_settlement(OnFocus::Blur);
}

#[test]
fn refocus_settlement_drops_disabled_editor() {
    assert_focus_revoked_in_settlement(OnFocus::Disable);
}

#[test]
fn refocus_settlement_drops_hidden_editor() {
    assert_focus_revoked_in_settlement(OnFocus::Hide);
}

#[test]
fn refocus_settlement_drops_unmounted_editor() {
    assert_focus_revoked_in_settlement(OnFocus::Unmount);
}

#[test]
fn refocus_settlement_respects_app_clearing_focus_in_next_commit() {
    let mut rt = runtime(true, true, OnFocus::Keep);
    rt.frame(0.0);
    focus_editor(&mut rt);
    assert_editor_focused(&rt, true);

    rt.update(|s, _| s.edit_mut().focused = false);
    rt.frame(0.0);
    assert_editor_focused(&rt, false);
    assert!(!rt.state.edit().focused);
}

#[test]
fn focused_field_keeps_focus_when_edit_binding_appears() {
    #[derive(Default)]
    struct State {
        ready: Tracked<bool>,
        edit: TextEdit,
        mounted: bool,
        hidden: bool,
        disabled: bool,
        retained: bool,
    }

    fn view(s: &State, _: &mut Cx<State>) -> El {
        let mut root = col();
        if s.mounted {
            let field = || {
                let ready = *s.ready;
                let empty = TextEdit::default();
                let field = text_input(
                    if ready { &s.edit } else { &empty },
                    TextStyle::new(14., 400.),
                )
                .key("editor")
                .size(180., 28.)
                .focusable(true);
                if ready {
                    field.on_edit(|s: &mut State| &mut s.edit)
                } else {
                    field
                }
            };
            let field = if s.retained {
                region("editor", field)
            } else {
                field()
            };
            root = root.child(col().hidden(s.hidden).disabled(s.disabled).child(field));
        }
        root
    }

    for retained in [false, true] {
        for case in ["keep", "unfocused", "disable", "hide", "unmount", "blur"] {
            let mut rt = Runtime::new(
                State {
                    mounted: true,
                    retained,
                    ..State::default()
                },
                view,
                (240., 80.),
                Env::new(false, 1.),
            );
            rt.frame(0.);
            if case != "unfocused" {
                rt.update(|_, tx| tx.focus("editor", true));
                rt.frame(0.);
                assert_eq!(rt.focused_key().as_deref(), Some("editor"));
                assert!(!rt.state.edit.focused, "no binding before readiness");
            }

            rt.update(|s, tx| {
                *s.ready = true;
                match case {
                    "disable" => s.disabled = true,
                    "hide" => s.hidden = true,
                    "unmount" => s.mounted = false,
                    "blur" => tx.blur(),
                    _ => {}
                }
            });
            rt.frame(0.);
            let keeps = case == "keep";
            assert_eq!(
                rt.focused_key().as_deref(),
                keeps.then_some("editor"),
                "{case}, retained: {retained}"
            );
            assert_eq!(rt.state.edit.focused, keeps, "{case}, retained: {retained}");

            rt.ime(Ime::Commit("typed".into()));
            rt.frame(0.);
            assert_eq!(rt.state.edit.text, if keeps { "typed" } else { "" });
        }
    }
}
