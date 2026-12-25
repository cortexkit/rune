//! The app's icon: the bundle's own, image bytes, or a light/dark pair (the Dock's on macOS, its
//! windows' and the taskbar's on Windows, its windows' on Linux), so an app needs no platform glue
//! of its own.

#[cfg(any(target_os = "macos", target_os = "windows", all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))))]
use std::sync::Mutex;

/// What the app's icon is: the bundle's (or executable's) own, one image, or a light/dark pair
/// that follows the app's Appearance. Pass it to [`set_app_icon_choice`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppIcon {
    /// The icon the app was built with. On macOS this hands the Dock back the bundle's compiled
    /// icon (`setApplicationIconImage(nil)`), so a layered icon keeps the system's dark and tinted
    /// styles.
    Bundle,
    /// One image, whatever the Appearance.
    Image(Vec<u8>),
    /// `light` under a light Appearance and `dark` under a dark one.
    Pair { light: Vec<u8>, dark: Vec<u8> },
}

impl AppIcon {
    /// The image shown when the app's Appearance is dark (`dark`) or light: `None` for the
    /// bundle's own icon. Pure, so a test can check the choice without AppKit.
    pub fn shown(&self, dark: bool) -> Option<&[u8]> {
        match self {
            AppIcon::Bundle => None,
            AppIcon::Image(bytes) => Some(bytes.as_slice()),
            AppIcon::Pair { light, dark: night } => Some(if dark { night.as_slice() } else { light.as_slice() }),
        }
    }

    /// Whether the shown icon changes with the Appearance.
    pub fn follows_appearance(&self) -> bool {
        matches!(self, AppIcon::Pair { .. })
    }

    /// The images it holds, to check before showing any.
    #[cfg(any(target_os = "macos", test))]
    fn images(&self) -> impl Iterator<Item = &[u8]> {
        let (a, b): (Option<&[u8]>, Option<&[u8]>) = match self {
            AppIcon::Bundle => (None, None),
            AppIcon::Image(bytes) => (Some(bytes.as_slice()), None),
            AppIcon::Pair { light, dark } => (Some(light.as_slice()), Some(dark.as_slice())),
        };
        a.into_iter().chain(b)
    }
}

/// The icon the app asked for and how many times it has asked, newest wins. `None` until it
/// asks, so Rune leaves the Dock alone.
#[cfg(target_os = "macos")]
static CURRENT: Mutex<Option<(u64, AppIcon)>> = Mutex::new(None);
/// The event loop has started, so AppKit is ours to call.
#[cfg(target_os = "macos")]
static LAUNCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The app's icon while it runs, in place of the bundle's or executable's. Call it from any
/// thread. A headless run sets nothing. Fails when the bytes aren't an image. The same as
/// `set_app_icon_choice(AppIcon::Image(bytes))`.
///
/// - **macOS:** `bytes` is an `.icns`, PNG, TIFF or anything else `NSImage` reads, shown as the
///   Dock and app-switcher icon. Before `run`, Rune sets it once the app finishes launching; a
///   later call replaces it. (`AppHandle::set_dock_icon` shows or hides the Dock icon instead.)
/// - **Windows:** `bytes` is a PNG, JPEG or ICO. Use a square image of at least 256 px, or an
///   ICO with 32 px and 256 px images for the small and large icons. Open and future windows
///   show it in their title bars, on the taskbar and in Alt+Tab.
/// - **Linux:** `bytes` is a PNG or JPEG, best square and 256 px or more. Open and future
///   windows carry it: on Wayland through
///   `xdg-toplevel-icon-v1` where the compositor has it (KWin, Labwc, Muffin; elsewhere the
///   compositor keeps using the desktop entry), on X11 as `_NET_WM_ICON`. Either way the window
///   shows it in title bars and window switchers when no desktop entry matches the app id.
/// - Does nothing elsewhere.
pub fn set_app_icon(bytes: impl Into<Vec<u8>>) -> Result<(), String> {
    set_app_icon_choice(AppIcon::Image(bytes.into())).map_err(|e| e.replacen("set_app_icon_choice", "set_app_icon", 1))
}

/// The app's icon: the bundle's own, one image, or a light/dark pair. Call it from any thread,
/// before `run` or later; a later call replaces the earlier one. A headless run sets nothing.
/// Fails when any of the bytes aren't an image.
///
/// - **macOS:** the Dock and app-switcher icon, set once the app finishes launching (AppKit
///   paints the bundle's icon over an earlier one). `AppIcon::Bundle` gives back the bundle's
///   compiled icon exactly as macOS shows it. `AppIcon::Pair` follows the app's
///   `effectiveAppearance`, with or without a window open, so an app that forces Light or Dark
///   gets the matching side. Finder's icon for the bundle doesn't change.
/// - **Windows:** as [`set_app_icon`] for `Image`. `Pair` checks both images and shows `light`
///   (Rune doesn't follow the taskbar's theme). `Bundle` restores the icon resource given to
///   `set_app_icon_resource` for open and future windows if the app gave
///   one, else Windows' default window icon (Rune doesn't load the executable's icon by itself).
/// - **Linux:** as [`set_app_icon`] for `Image`. `Pair` checks both images and shows `light`.
///   `Bundle` clears the icon from open and future windows so the compositor or
///   window manager finds one through the app's desktop entry.
/// - Does nothing elsewhere.
pub fn set_app_icon_choice(icon: AppIcon) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use std::sync::atomic::Ordering;
        if icon.images().any(|bytes| decode(bytes).is_none()) {
            return Err("set_app_icon_choice: the bytes aren't an image AppKit reads".into());
        }
        let prev = {
            let mut current = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
            let asked = current.as_ref().map_or(0, |(n, _)| n + 1);
            current.replace((asked, icon))
        };
        drop(prev);
        if LAUNCHED.load(Ordering::SeqCst) { crate::platform::main_queue::on_main(apply); }
    }
    #[cfg(target_os = "windows")]
    {
        let next = match icon {
            AppIcon::Bundle => {
                let resource = *RESOURCE.lock().unwrap_or_else(|e| e.into_inner());
                resource.map(WindowsIcon::Resource)
            }
            AppIcon::Image(bytes) => Some(windows_pixels(&bytes)?),
            AppIcon::Pair { light, dark } => {
                windows_images(&dark)?;
                Some(windows_pixels(&light)?)
            }
        };
        let prev = std::mem::replace(&mut *WINDOWS.lock().unwrap_or_else(|e| e.into_inner()), next);
        drop(prev);
        desktop::wake();
    }
    #[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
    {
        let next = match icon {
            AppIcon::Bundle => None,
            AppIcon::Image(bytes) => Some(linux_pixels(&bytes)?),
            AppIcon::Pair { light, dark } => {
                image::load_from_memory(&dark).map_err(|e| icon_err(&e))?;
                Some(linux_pixels(&light)?)
            }
        };
        let prev = std::mem::replace(&mut *LINUX.lock().unwrap_or_else(|e| e.into_inner()), next);
        drop(prev);
        desktop::wake();
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))))]
    let _ = icon;
    Ok(())
}

/// `set_app_icon_choice`'s decode error, built off the hot path only when the bytes don't decode.
#[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))))]
#[cold]
#[inline(never)]
fn icon_err(e: &dyn std::fmt::Display) -> String {
    format!("set_app_icon_choice: {e}")
}

/// Windows: the app's icon from the executable's own icon resource `id` (the one Explorer shows),
/// in place of `set_app_icon`'s bytes: each window loads it at the size it shows with
/// `LoadImageW`, so nothing is decoded or resized at launch. Give the resource bitmap images up to
/// 128 px (a PNG-compressed image larger than that is never asked for). Call it before `run`.
#[cfg(target_os = "windows")]
pub fn set_app_icon_resource(id: u16) {
    *RESOURCE.lock().unwrap_or_else(|e| e.into_inner()) = Some(id);
    let prev = WINDOWS.lock().unwrap_or_else(|e| e.into_inner()).replace(WindowsIcon::Resource(id));
    drop(prev);
}

/// Windows: where each new window's `HICON`s come from. The small one draws in the title bar and
/// the taskbar's small mode; the big one on the taskbar and in Alt+Tab, where Windows scales it to
/// the display's DPI.
#[cfg(target_os = "windows")]
#[derive(Clone)]
enum WindowsIcon {
    /// Pixels at the two sizes, from `set_app_icon`.
    Pixels { small: Vec<u8>, big: Vec<u8> },
    /// The executable's icon resource, from `set_app_icon_resource`.
    Resource(u16),
}

#[cfg(target_os = "windows")]
static WINDOWS: Mutex<Option<WindowsIcon>> = Mutex::new(None);
/// The icon resource `set_app_icon_resource` named, which `AppIcon::Bundle` goes back to.
#[cfg(target_os = "windows")]
static RESOURCE: Mutex<Option<u16>> = Mutex::new(None);
#[cfg(target_os = "windows")]
const SMALL: u32 = 32;
#[cfg(target_os = "windows")]
const BIG: u32 = 256;
/// The big icon taken from the exe's resources: the largest size an icon resource keeps as a
/// bitmap. Its 256 px image is a PNG, which `LoadImageW` decodes through WIC (`WindowsCodecs.dll`
/// and `IconCodecService.dll` loaded on the UI thread before the first frame); 128 px still
/// covers the taskbar and Alt+Tab at 400%.
#[cfg(target_os = "windows")]
const BIG_RESOURCE: u32 = 128;

#[cfg(target_os = "windows")]
fn windows_pixels(bytes: &[u8]) -> Result<WindowsIcon, String> {
    let (a, b) = windows_images(bytes)?;
    let (small, big) = if let Some(b) = b {
        (
            resize::resize_icon_rgba(a.width(), a.height(), a.as_raw(), SMALL, SMALL),
            resize::resize_icon_rgba(b.width(), b.height(), b.as_raw(), BIG, BIG),
        )
    } else {
        resize::resize_icon_pair(a.width(), a.height(), a.as_raw(), SMALL, BIG)
    };
    Ok(WindowsIcon::Pixels { small, big })
}

#[cfg(target_os = "windows")]
fn windows_images(bytes: &[u8]) -> Result<(image::RgbaImage, Option<image::RgbaImage>), String> {
    if bytes.starts_with(&ico::SIGNATURE) {
        ico::images(bytes, SMALL, BIG).map_err(|e| icon_err(&e))
    } else {
        let image = image::load_from_memory(bytes).map_err(|e| icon_err(&e))?;
        Ok((image.into_rgba8(), None))
    }
}

/// Linux: the icon's square RGBA pixels, `LINUX_SIZE` on a side.
#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
static LINUX: Mutex<Option<Vec<u8>>> = Mutex::new(None);
/// Linux: one size serves both protocols; the compositor or window manager scales it down.
#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
const LINUX_SIZE: u32 = 256;

#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
fn linux_pixels(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let image = image::load_from_memory(bytes).map_err(|e| icon_err(&e))?.into_rgba8();
    let (w, h) = image.dimensions();
    Ok(resize::resize_icon_rgba(w, h, image.as_raw(), LINUX_SIZE, LINUX_SIZE))
}

#[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))))]
pub(crate) mod desktop;
#[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))))]
pub(crate) use desktop::with_icon;

#[cfg(any(target_os = "windows", all(test, not(target_arch = "wasm32"))))]
mod ico;

/// Whether the app has asked for a custom icon (`AppIcon::Image` or `AppIcon::Pair`) rather
/// than leaving the bundle's/executable's default icon in place.
#[cfg(all(target_os = "macos", test))]
pub(crate) fn has_custom_icon() -> bool {
    CURRENT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|(_, icon)| !matches!(icon, AppIcon::Bundle))
}

/// The event loop exists: registers a one-shot `NSApplicationDidFinishLaunchingNotification`
/// observer so an icon asked for before `run` (or during launch) is applied only after AppKit
/// finishes launching and winit has set the activation policy for bare executables, instead of
/// racing `-[NSApplication finishLaunching]` via an earlier main-queue dispatch.
#[cfg(target_os = "macos")]
pub(crate) fn launched() {
    mac::observe_launch();
}

/// Each turn of the event loop: fallback if AppKit had already finished launching before
/// `launched()` registered its notification observer. Once launch has settled this is one
/// atomic load.
#[cfg(target_os = "macos")]
pub(crate) fn settle() {
    if LAUNCHED.load(std::sync::atomic::Ordering::Acquire) || crate::platform::macos::launching() {
        return;
    }
    mac::finish_launch();
}

#[cfg(target_os = "macos")]
pub(crate) fn decode(bytes: &[u8]) -> Option<objc2::rc::Retained<objc2_app_kit::NSImage>> {
    use objc2::AnyThread;
    use objc2_app_kit::NSImage;
    use objc2_foundation::NSData;
    // NSImage may be created and read on any thread; it's nil for data it can't read.
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes))?;
    // An image with no readable representation has no size.
    let size = image.size();
    (size.width > 0.0 && size.height > 0.0).then_some(image)
}

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac::apply;
#[cfg(any(not(target_arch = "wasm32"), feature = "png", test))]
pub(crate) mod resize;

#[cfg(test)]
#[path = "app_icon_tests.rs"]
mod tests;
