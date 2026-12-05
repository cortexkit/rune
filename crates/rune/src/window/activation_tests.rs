use super::*;

#[test]
fn wayland_does_not_attempt_tokenless_activation() {
    use winit::raw_window_handle::{RawWindowHandle, WaylandWindowHandle};

    // The test only checks the handle kind; the surface is never dereferenced.
    let raw = RawWindowHandle::Wayland(WaylandWindowHandle::new(std::ptr::NonNull::dangling()));
    assert_eq!(
        on_unix(raw, || panic!("Wayland must not send an X11 request")),
        WindowActivation::Unsupported
    );
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
#[test]
fn tx_activation_routes_to_the_matching_live_host_only() {
    let main = WindowHandle::new("main");
    let target = WindowHandle::new("target");
    let _main = Route::register(&main);
    let registered = Route::register(&target);

    assert_eq!(
        routes::apply("target", |handle| {
            assert!(std::sync::Arc::ptr_eq(&handle.native, &target.native));
            WindowActivation::Activated
        }),
        WindowActivation::Activated
    );
    assert_eq!(
        crate::Tx::default().raise_and_focus("missing"),
        WindowActivation::Unavailable
    );

    let replacement = WindowHandle::new("target");
    let new_host = Route::register(&replacement);
    drop(registered);
    assert_eq!(
        routes::apply("target", |handle| {
            assert!(std::sync::Arc::ptr_eq(&handle.native, &replacement.native));
            WindowActivation::Requested
        }),
        WindowActivation::Requested
    );
    drop(new_host);
    assert_eq!(
        routes::apply("target", |_| panic!("host has ended")),
        WindowActivation::Unavailable
    );
}
