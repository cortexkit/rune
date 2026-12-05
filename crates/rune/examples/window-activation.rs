//! Run with `cargo run -p rune --example window-activation` in a desktop session.
//! Minimize the target using its button, then click "Restore after one second" in the controller.
//! Stay in the app. After the target returns, type without clicking it; its key count should rise.
//! "Restore now" exercises the immediate input-handler path. On Wayland both requests should
//! report `Unsupported` in the controller and leave the target minimized.

use rune::{
    AppSpec, Color, Cx, El, RunOptions, Tx, WindowActivation, WindowOptions, WindowSpec, col,
    oklch, run_windows_with, text,
};

const TARGET: &str = "activation-target";

#[derive(Default)]
struct Controller {
    due: Option<f64>,
    result: Option<WindowActivation>,
}

fn button(label: &str) -> El {
    text(label)
        .color(Color::WHITE)
        .padding(10.0)
        .fill(oklch(0.42, 0.12, 258.0))
}

fn controller(s: &Controller, _: &mut Cx<Controller>) -> El {
    let status = if s.due.is_some() {
        "Waiting one second…".to_owned()
    } else {
        s.result.map_or_else(
            || "Minimize the target window first.".to_owned(),
            |r| format!("Result: {r:?}"),
        )
    };
    col()
        .padding(16.0)
        .gap(8.0)
        .child(text(status))
        .child(button("Restore now").on_press_tx(|s: &mut Controller, tx| {
            s.due = None;
            s.result = Some(tx.raise_and_focus(TARGET));
        }))
        .child(
            button("Restore after one second").on_press_tx(|s: &mut Controller, tx| {
                let due = tx.clock() + 1.0;
                s.due = Some(due);
                tx.wake_at(due);
            }),
        )
}

fn target(keys: &usize, _: &mut Cx<usize>) -> El {
    col()
        .padding(16.0)
        .gap(8.0)
        .child(text(format!("Keys received: {keys}")))
        .child(button("Minimize target").on_press_tx(|_: &mut usize, tx: &mut Tx| tx.minimize()))
}

fn main() {
    run_windows_with(RunOptions::default(), |_| {
        let controls: AppSpec<Controller> = AppSpec {
            poll: Some(|s, _, tx| {
                if s.due.is_none_or(|due| tx.clock() < due) {
                    return false;
                }
                s.due = None;
                s.result = Some(tx.raise_and_focus(TARGET));
                true
            }),
            ..AppSpec::new(
                "Activation controller",
                (350.0, 180.0),
                Controller::default,
                controller,
            )
        };
        let target = AppSpec {
            on_key: Some(|keys, _, _| {
                *keys += 1;
                true
            }),
            ..AppSpec::new("Activation target", (300.0, 140.0), || 0, target)
        };
        [
            WindowSpec::new("controller", controls)
                .options(WindowOptions {
                    position: Some((100, 120)),
                    ..Default::default()
                })
                .boxed(),
            WindowSpec::new(TARGET, target)
                .options(WindowOptions {
                    position: Some((500, 120)),
                    ..Default::default()
                })
                .boxed(),
        ]
    });
}
