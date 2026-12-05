//! Immediate, user-initiated activation of an existing window.

use super::WindowHandle;

/// Result of [`WindowHandle::raise_and_focus`] or [`crate::Tx::raise_and_focus`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WindowActivation {
    /// The window became active or was already active.
    Activated,
    /// The request was sent, but the window system confirms activation asynchronously.
    Requested,
    /// The platform does not support this operation (for example Wayland without a token).
    Unsupported,
    /// The window is hidden or closed, or the key does not identify a window.
    Unavailable,
    /// The platform rejected the request or the request could not be sent.
    Denied,
}

pub(super) fn raise(handle: &WindowHandle) -> WindowActivation {
    #[cfg(any(
        target_os = "windows",
        all(unix, not(any(target_os = "android", target_os = "ios")))
    ))]
    {
        let Ok(window) = handle.window() else {
            return WindowActivation::Unavailable;
        };
        if handle
            .native
            .concealed
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return WindowActivation::Unavailable;
        }
        #[cfg(target_os = "macos")]
        {
            crate::platform::macos::raise_and_focus(&window)
        }
        #[cfg(target_os = "windows")]
        {
            crate::platform::win32::raise_and_focus(&window)
        }
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "android", target_os = "ios"))
        ))]
        {
            use winit::raw_window_handle::HasWindowHandle;
            let Ok(raw) = window.window_handle() else {
                return WindowActivation::Unavailable;
            };
            on_unix(raw.as_raw(), || {
                #[cfg(x11)]
                {
                    crate::platform::x11::activation::raise_and_focus(&window)
                }
                #[cfg(not(x11))]
                {
                    WindowActivation::Unsupported
                }
            })
        }
    }
    #[cfg(not(any(
        target_os = "windows",
        all(unix, not(any(target_os = "android", target_os = "ios")))
    )))]
    {
        let _ = handle;
        WindowActivation::Unsupported
    }
}

#[cfg(any(
    test,
    all(
        unix,
        not(any(target_os = "macos", target_os = "android", target_os = "ios"))
    )
))]
fn on_unix(
    raw: winit::raw_window_handle::RawWindowHandle,
    x11: impl FnOnce() -> WindowActivation,
) -> WindowActivation {
    use winit::raw_window_handle::RawWindowHandle;
    match raw {
        RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_) => x11(),
        // Wayland activation needs an asynchronous token exchange with the compositor.
        _ => WindowActivation::Unsupported,
    }
}

pub(crate) fn raise_by_key(key: &str) -> WindowActivation {
    #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
    {
        routes::apply(key, WindowHandle::raise_and_focus)
    }
    #[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))]
    {
        let _ = key;
        WindowActivation::Unsupported
    }
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub(super) use routes::Route;

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
mod routes {
    use super::{WindowActivation, WindowHandle};
    use std::{cell::RefCell, collections::HashMap, sync::Arc};

    // The host and the input handler share a UI thread. Keeping this lookup separate from the
    // host lets a handler activate a sibling without reborrowing the event loop's host list.
    thread_local! {
        static WINDOWS: RefCell<HashMap<Arc<str>, WindowHandle>> = RefCell::default();
    }

    pub(in crate::window) struct Route(WindowHandle);

    impl Route {
        pub(in crate::window) fn register(handle: &WindowHandle) -> Self {
            WINDOWS.with_borrow_mut(|windows| {
                windows.insert(handle.key.clone(), handle.clone());
            });
            Self(handle.clone())
        }
    }

    impl Drop for Route {
        fn drop(&mut self) {
            let _removed = WINDOWS.try_with(|windows| {
                let mut windows = windows.borrow_mut();
                if windows
                    .get(self.0.key())
                    .is_some_and(|handle| Arc::ptr_eq(&handle.native, &self.0.native))
                {
                    windows.remove(self.0.key());
                }
            });
        }
    }

    pub(super) fn apply(
        key: &str,
        activate: impl FnOnce(&WindowHandle) -> WindowActivation,
    ) -> WindowActivation {
        // Release the borrow before the OS call, which can dispatch native focus messages.
        let handle = WINDOWS.with_borrow(|windows| windows.get(key).cloned());
        handle
            .as_ref()
            .map_or(WindowActivation::Unavailable, activate)
    }
}

#[cfg(test)]
#[path = "activation_tests.rs"]
mod tests;
