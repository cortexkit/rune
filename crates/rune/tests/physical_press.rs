//! A physical key belongs to the press or submission it triggers, not to an
//! accessibility action in the same frame.

use accesskit::Action;
use rune::{
    Cx, El, Env, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime, TextEdit, TextStyle,
    Tx, col, el, text_input,
};

type Log = Vec<(&'static str, bool)>;

fn physical_press(tx: &Tx) -> bool {
    tx.physical_key().is_some() && !tx.key_repeat()
}

fn scene() -> Runtime<Log> {
    fn view(_: &Log, _: &mut Cx<Log>) -> El {
        col()
            .size(240.0, 160.0)
            .child(
                el().key("button")
                    .role("button")
                    .label("Details")
                    .size(120.0, 30.0)
                    .focusable(true)
                    .press_on_return()
                    .on_press(|log: &mut Log, tx: &mut Tx| log.push(("button", physical_press(tx))))
                    .on_secondary_press(|log: &mut Log, _, tx| {
                        log.push(("secondary", physical_press(tx)))
                    }),
            )
            .child(
                el().key("default")
                    .size(120.0, 30.0)
                    .default_button()
                    .on_press(|log: &mut Log, tx: &mut Tx| {
                        log.push(("default", physical_press(tx)))
                    }),
            )
    }
    let mut rt = Runtime::new(Log::new(), view, (240.0, 160.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn enter() -> KeyEvent {
    KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    }
}

#[test]
fn physical_return_and_logical_return_on_the_default_button_are_distinct() {
    let mut rt = scene();
    rt.key_with(enter(), PhysicalKeyCode::Enter, None);
    rt.key(enter());
    rt.frame(0.016);
    assert_eq!(rt.state, [("default", true), ("default", false)]);
}

#[test]
fn space_activates_a_focused_control_once_and_preserves_its_code() {
    let mut rt = scene();
    rt.update(|_, tx| tx.focus("button", true));
    rt.frame(0.0);
    let key = KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    };
    rt.key_with(key.clone(), PhysicalKeyCode::Space, None);
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::Space,
            mods: Mods::default(),
            pressed: true,
            repeat: true,
            text: None,
            consumed_mods: Default::default(),
        },
        key.clone(),
        None,
    );
    rt.key(key);
    rt.frame(0.016);
    assert_eq!(rt.state, [("button", true), ("button", false)]);
}

#[test]
fn a_menu_item_sees_the_actual_code_not_a_guess_from_the_logical_key() {
    fn menu(_: &Vec<Option<PhysicalKeyCode>>, _: &mut Cx<Vec<Option<PhysicalKeyCode>>>) -> El {
        col().role("menu").focus_group().size(240.0, 100.0).child(
            el().key("open")
                .role("menuitem")
                .label("Open")
                .focusable(true)
                .size(100.0, 30.0)
                .on_press(|log: &mut Vec<Option<PhysicalKeyCode>>, tx: &mut Tx| {
                    log.push(tx.physical_key())
                }),
        )
    }
    let mut rt = Runtime::new(Vec::new(), menu, (240.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|_, tx| tx.focus("open", true));
    rt.frame(0.0);
    rt.key_with(enter(), PhysicalKeyCode::NumpadEnter, None);
    rt.key(enter());
    rt.frame(0.016);
    assert_eq!(rt.state, [Some(PhysicalKeyCode::NumpadEnter), None]);
}

#[test]
fn return_in_a_field_preserves_the_code_for_submit_or_default_but_not_for_text_changes() {
    #[derive(Default)]
    struct Form {
        field: TextEdit,
        log: Log,
        submit: bool,
    }
    fn view(s: &Form, _: &mut Cx<Form>) -> El {
        let mut field = text_input(&s.field, TextStyle::new(14.0, 400.0))
            .single_line()
            .key("name")
            .label("Name")
            .size(120.0, 32.0)
            .on_edit(|s: &mut Form| &mut s.field)
            .on_input_change(|s: &mut Form, tx| s.log.push(("change", physical_press(tx))));
        if s.submit {
            field = field.on_submit(|s: &mut Form, tx| s.log.push(("submit", physical_press(tx))));
        }
        col().size(240.0, 160.0).child(field).child(
            el().key("default")
                .size(120.0, 30.0)
                .default_button()
                .on_press(|s: &mut Form, tx: &mut Tx| s.log.push(("default", physical_press(tx)))),
        )
    }
    for (submit, action) in [(true, "submit"), (false, "default")] {
        let mut rt = Runtime::new(
            Form {
                submit,
                ..Form::default()
            },
            view,
            (240.0, 160.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.update(|_, tx| tx.focus("name", true));
        rt.frame(0.0);
        rt.key_with(
            KeyEvent {
                key: Key::Text("a".into()),
                mods: Mods::default(),
            },
            PhysicalKeyCode::KeyA,
            Some('a'),
        );
        rt.key_with(enter(), PhysicalKeyCode::Enter, None);
        rt.key(enter());
        rt.frame(0.016);
        assert_eq!(
            rt.state.log,
            [("change", false), (action, true), (action, false)]
        );
    }
}

#[test]
fn a_focused_button_does_not_pass_the_key_origin_to_the_next_action() {
    let mut rt = scene();
    rt.update(|_, tx| tx.focus("button", true));
    rt.frame(0.0);
    rt.key_with(enter(), PhysicalKeyCode::Enter, None);
    assert!(rt.accessibility_action("button", Action::Click, None));
    assert!(rt.accessibility_action("button", Action::ShowContextMenu, None));
    rt.frame(0.016);
    rt.update(|log, tx| log.push(("update", physical_press(tx))));
    assert_eq!(
        rt.state,
        [
            ("button", true),
            ("button", false),
            ("secondary", false),
            ("update", false)
        ]
    );
}

#[test]
fn a_window_key_handler_only_sees_an_initial_physical_down() {
    let mut rt = scene();
    rt.on_key = Some(|log, _, tx| {
        log.push(("key", physical_press(tx)));
        true
    });
    let mods = Mods::default();
    let key = KeyEvent {
        key: Key::Text("a".into()),
        mods,
    };
    rt.key_with(key.clone(), PhysicalKeyCode::KeyA, Some('a'));
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::KeyA,
            mods,
            pressed: true,
            repeat: true,
            text: None,
            consumed_mods: Default::default(),
        },
        key.clone(),
        Some('a'),
    );
    rt.key(key);
    rt.frame(0.016);
    assert_eq!(rt.state, [("key", true), ("key", false), ("key", false)]);
}
