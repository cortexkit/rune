use super::{
    DeviceEventListenEffect, DeviceEventListenEvent, DeviceEventListenState,
    HoverCoalesceEffect, HoverCoalesceEvent, HoverCoalesceState, PendingDisplayTicks,
    PendingHover, step_device_event_listen, step_hover_coalesce,
};

#[test]
fn pending_display_ticks_deduplicate_per_slot_and_preserve_order() {
    let mut q = PendingDisplayTicks::default();
    assert!(q.take().is_empty());
    q.push(2);
    q.push(0);
    q.push(2);
    q.push(1);
    q.push(0);
    assert_eq!(q.take(), vec![2, 0, 1]);
    assert!(q.take().is_empty(), "take drains the queue");

    q.push(3);
    q.clear();
    assert!(q.take().is_empty(), "clear discards pending ticks");
}

#[test]
fn hover_coalesce_overwrites_same_window_and_flushes_before_other_events() {
    let mut state: HoverCoalesceState<u32, (i32, i32), u64> = HoverCoalesceState::default();
    let hover = |slot, window, position, arrived_at| PendingHover { slot, window, position, arrived_at };

    // Consecutive pure-hover moves on the same window overwrite in place, keeping latest arrival timestamp.
    assert!(step_hover_coalesce(&mut state, HoverCoalesceEvent::PureHover(hover(0, 10, (1, 2), 100))).is_empty());
    assert!(step_hover_coalesce(&mut state, HoverCoalesceEvent::PureHover(hover(0, 10, (3, 4), 101))).is_empty());
    assert!(step_hover_coalesce(&mut state, HoverCoalesceEvent::PureHover(hover(0, 10, (5, 6), 102))).is_empty());

    // Flushing before a click, wheel, leave, or about_to_wait dispatches only the latest move and timestamp.
    let flushed: Vec<_> = step_hover_coalesce(&mut state, HoverCoalesceEvent::Flush).into_iter().collect();
    assert_eq!(flushed, vec![HoverCoalesceEffect::Dispatch(hover(0, 10, (5, 6), 102))]);
    assert_eq!(state, HoverCoalesceState::Idle);
    assert!(step_hover_coalesce(&mut state, HoverCoalesceEvent::Flush).is_empty());

    // Moving onto a second window flushes the first window's pending hover in order.
    assert!(step_hover_coalesce(&mut state, HoverCoalesceEvent::PureHover(hover(0, 10, (7, 8), 200))).is_empty());
    let switched: Vec<_> = step_hover_coalesce(&mut state, HoverCoalesceEvent::PureHover(hover(1, 20, (9, 10), 201)))
        .into_iter()
        .collect();
    assert_eq!(switched, vec![HoverCoalesceEffect::Dispatch(hover(0, 10, (7, 8), 200))]);
    assert_eq!(state, HoverCoalesceState::Pending(hover(1, 20, (9, 10), 201)));

    // Discarding on exit drops pending hover without dispatching.
    assert!(step_hover_coalesce(&mut state, HoverCoalesceEvent::Discard).is_empty());
    assert_eq!(state, HoverCoalesceState::Idle);
}

#[test]
fn device_event_listen_transitions_only_when_raw_motion_demand_changes() {
    use winit::event_loop::DeviceEvents;

    let mut state = DeviceEventListenState::default();
    let eff: Vec<_> = step_device_event_listen(
        &mut state,
        DeviceEventListenEvent::Sync { wants_raw_motion: false },
    )
    .into_iter()
    .collect();
    assert_eq!(eff, vec![DeviceEventListenEffect::Set(DeviceEvents::Never)]);
    assert!(
        step_device_event_listen(
            &mut state,
            DeviceEventListenEvent::Sync { wants_raw_motion: false },
        )
        .is_empty(),
        "steady false must not re-register OS raw input",
    );

    let eff: Vec<_> = step_device_event_listen(
        &mut state,
        DeviceEventListenEvent::Sync { wants_raw_motion: true },
    )
    .into_iter()
    .collect();
    assert_eq!(eff, vec![DeviceEventListenEffect::Set(DeviceEvents::WhenFocused)]);
    assert!(
        step_device_event_listen(
            &mut state,
            DeviceEventListenEvent::Sync { wants_raw_motion: true },
        )
        .is_empty(),
        "steady true must not re-register OS raw input",
    );

    let eff: Vec<_> = step_device_event_listen(
        &mut state,
        DeviceEventListenEvent::Sync { wants_raw_motion: false },
    )
    .into_iter()
    .collect();
    assert_eq!(eff, vec![DeviceEventListenEffect::Set(DeviceEvents::Never)]);

    assert!(step_device_event_listen(&mut state, DeviceEventListenEvent::Reset).is_empty());
    assert_eq!(state, DeviceEventListenState::Unknown);
}

#[test]
fn event_loop_hook_names_window_events_and_wakes_by_kind() {
    use super::{WakeEvent, window_event_kind, user_event_kind};
    use crate::LoopEventKind as Kind;
    use winit::event::{DeviceId, ElementState, Ime, MouseButton, WindowEvent};

    let device_id = DeviceId::dummy();
    assert_eq!(window_event_kind(&WindowEvent::Resized(winit::dpi::PhysicalSize::new(800, 600))), Kind::Resize);
    assert_eq!(window_event_kind(&WindowEvent::ModifiersChanged(Default::default())), Kind::Key);
    assert_eq!(window_event_kind(&WindowEvent::Ime(Ime::Enabled)), Kind::Key);
    assert_eq!(window_event_kind(&WindowEvent::CursorLeft { device_id }), Kind::Pointer);
    assert_eq!(
        window_event_kind(&WindowEvent::MouseInput { device_id, state: ElementState::Pressed, button: MouseButton::Left }),
        Kind::Pointer,
    );
    assert_eq!(window_event_kind(&WindowEvent::RedrawRequested), Kind::Redraw);
    assert_eq!(window_event_kind(&WindowEvent::Focused(true)), Kind::Window);
    assert_eq!(window_event_kind(&WindowEvent::Moved(winit::dpi::PhysicalPosition::new(0, 0))), Kind::Window);
    assert_eq!(user_event_kind(&WakeEvent::DisplaysChanged), Kind::Displays);
    assert_eq!(user_event_kind(&WakeEvent::App(0)), Kind::User);
}
