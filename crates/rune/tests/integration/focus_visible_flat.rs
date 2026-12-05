use rune::render::{KIND_INSET, KIND_RECT, KIND_SHADOW};
use rune::{Color, Cx, El, Env, Key, KeyEvent, Mods, Runtime, Shadow, col, el};

fn view(keyboard_only: &bool, _: &mut Cx<bool>) -> El {
    let shell = el()
        .size(100.0, 40.0)
        .fill(Color::BLACK)
        .hover(Color::WHITE)
        .shadow(2.0, 4.0, Color::BLACK)
        .box_shadow(Shadow {
            y: 1.0,
            blur: 2.0,
            color: Color::WHITE,
            inset: true,
            ..Shadow::default()
        })
        .child(el().key("editor").w_full().h_full().focusable(true));
    let shell = if *keyboard_only {
        shell.focus_visible_within_flat()
    } else {
        shell.focus_within_flat()
    };
    col()
        .padding(16.0)
        .gap(8.0)
        .child(shell)
        .child(el().key("next").size(100.0, 40.0).focusable(true))
}

fn assert_flat(rt: &Runtime<bool>, flat: bool) {
    let fill = if flat { Color::BLACK } else { Color::WHITE }.premul(1.0);
    assert!(
        rt.instances()
            .iter()
            .any(|i| i.params[1] == KIND_RECT && i.fill == fill),
        "hover paint: expected flat = {flat}"
    );
    for kind in [KIND_SHADOW, KIND_INSET] {
        assert_eq!(
            rt.instances().iter().any(|i| i.params[1] == kind),
            !flat,
            "shadow kind {kind}: expected flat = {flat}"
        );
    }
}

#[test]
fn visible_flattening_follows_keyboard_focus_within() {
    for keyboard_only in [true, false] {
        let mut rt = Runtime::new(keyboard_only, view, (150.0, 140.0), Env::new(true, 1.0));
        rt.set_tab_visits_controls(true);
        rt.set_srgb_blend(false);
        rt.frame(0.0);
        let (x, y) = rt.find("editor").unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        assert_flat(&rt, false);

        for target in ["editor", "next"] {
            rt.key(KeyEvent {
                key: Key::Tab,
                mods: Mods::default(),
            });
            rt.frame(0.0);
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| e.focused && e.key.as_deref() == Some(target))
            );
            assert_flat(&rt, target == "editor");
        }

        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.focused && !e.focus_visible && e.key.as_deref() == Some("editor"))
        );
        assert_flat(&rt, !keyboard_only);
    }
}
