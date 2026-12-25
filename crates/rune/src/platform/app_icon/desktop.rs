//! Wake the native loop to apply the latest icon choice to its existing windows.

use super::*;
use winit::window::{Icon, Window, WindowAttributes};

static WAKE: Mutex<Option<crate::runtime::Waker>> = Mutex::new(None);

/// Only a native desktop run installs a wake; before launch, windows read the cached choice.
pub(crate) fn install_wake(wake: crate::runtime::Waker) -> WakeGuard {
    *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(wake);
    WakeGuard
}

pub(crate) struct WakeGuard;

impl Drop for WakeGuard {
    fn drop(&mut self) {
        let prev = WAKE.lock().unwrap_or_else(|e| e.into_inner()).take();
        drop(prev);
    }
}

pub(super) fn wake() {
    let wake = WAKE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(wake) = wake { wake(); }
}

#[derive(Default)]
pub(crate) struct WindowIcons {
    window: Option<Icon>,
    #[cfg(target_os = "windows")]
    taskbar: Option<Icon>,
}

impl WindowIcons {
    #[cfg(target_os = "windows")]
    pub(crate) fn current() -> Option<Self> {
        use winit::platform::windows::IconExtWindows;

        let icon = WINDOWS.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
        let (window, taskbar) = match icon {
            WindowsIcon::Pixels { small, big } => (Icon::from_rgba(small, SMALL, SMALL).ok(), Icon::from_rgba(big, BIG, BIG).ok()),
            WindowsIcon::Resource(id) => {
                let at = |px| Icon::from_resource(id, Some(winit::dpi::PhysicalSize::new(px, px))).ok();
                (at(SMALL), at(BIG_RESOURCE))
            }
        };
        Some(Self { window, taskbar })
    }

    #[cfg(not(target_os = "windows"))]
    pub(crate) fn current() -> Option<Self> {
        let rgba = LINUX.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
        Some(Self { window: Icon::from_rgba(rgba, LINUX_SIZE, LINUX_SIZE).ok() })
    }

    pub(crate) fn apply(&self, window: &Window) {
        window.set_window_icon(self.window.clone());
        #[cfg(target_os = "windows")]
        winit::platform::windows::WindowExtWindows::set_taskbar_icon(window, self.taskbar.clone());
    }
}

pub(crate) fn with_icon(attrs: WindowAttributes) -> WindowAttributes {
    let Some(icons) = WindowIcons::current() else { return attrs };
    let attrs = attrs.with_window_icon(icons.window);
    #[cfg(target_os = "windows")]
    let attrs = winit::platform::windows::WindowAttributesExtWindows::with_taskbar_icon(attrs, icons.taskbar);
    attrs
}
