//! Process-wide opt-in to constructing Vulkan instances directly from system drivers.

#[cfg(target_os = "linux")]
#[path = "linux_vulkan_direct/instance.rs"]
mod instance;
#[cfg(target_os = "linux")]
#[path = "linux_vulkan_direct/manifests.rs"]
mod manifests;

#[cfg(target_os = "linux")]
pub(super) fn wgpu_instance() -> Result<wgpu::Instance, String> {
    // The ordinary and unlimited requests use the same loader-free instance.
    static DIRECT: std::sync::Mutex<Option<wgpu::Instance>> = std::sync::Mutex::new(None);
    let mut cached = DIRECT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(instance) = cached
        .as_ref()
        .filter(|i| crate::gpu::health::instance_is_current(i))
    {
        return Ok(instance.clone());
    }
    let instance = instance::create()?;
    *cached = Some(instance.clone());
    Ok(instance)
}

/// Why Rune could not enable loader-free Vulkan.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LinuxVulkanDirectError {
    /// Loader-free Vulkan was already enabled in this process.
    AlreadyEnabled,
    /// An app or GPU was already created in this process.
    AlreadyStarted,
}

impl std::fmt::Display for LinuxVulkanDirectError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(match self {
            Self::AlreadyEnabled => "loader-free Vulkan is already enabled",
            Self::AlreadyStarted => "enable loader-free Vulkan before creating a Rune App or GPU",
        })
    }
}

impl std::error::Error for LinuxVulkanDirectError {}

/// Use system Vulkan drivers directly instead of loading the Vulkan loader on Linux.
///
/// Call exactly once, before creating the first [`crate::App`] or initializing any Rune GPU
/// (including GPU warmup). Rune does not look up Vulkan layers or use another backend in this
/// mode. GPU initialization fails if no trusted system driver can serve the session. This is a
/// no-op on other platforms. It fixes Rune's choice of Vulkan entry point, not what the system
/// driver, dynamic linker or app-owned dependencies may load in the process.
///
/// Linux windows start on Vulkan in this mode rather than starting on the CPU and handing off
/// later. This lets [`crate::App::try_run`] report failures opening the first window.
///
/// Rune does not create or use its persistent Vulkan pipeline cache in this mode.
///
/// To disable vendor shader disk caches, set `MESA_SHADER_CACHE_DISABLE=true` and
/// `__GL_SHADER_DISK_CACHE=0` before any thread exists. Rune does not set either variable.
pub fn use_linux_vulkan_without_loader() -> Result<(), LinuxVulkanDirectError> {
    #[cfg(target_os = "linux")]
    {
        let mut mode = MODE.lock().unwrap_or_else(|e| e.into_inner());
        match *mode {
            Mode::Unset => {
                // Persistent cache data is user-writable, unlike the system drivers selected here.
                rune_render::pipelines::vulkan_cache::runtime::forbid_persistent_cache();
                *mode = Mode::LoaderFree;
            }
            Mode::LoaderFree => return Err(LinuxVulkanDirectError::AlreadyEnabled),
            Mode::Default => return Err(LinuxVulkanDirectError::AlreadyStarted),
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
enum Mode {
    Unset,
    LoaderFree,
    Default,
}

#[cfg(target_os = "linux")]
static MODE: std::sync::Mutex<Mode> = std::sync::Mutex::new(Mode::Unset);

/// Freeze the mode before an App, instance or externally supplied GPU can be used.
#[cfg(target_os = "linux")]
pub(crate) fn start() -> bool {
    let mut mode = MODE.lock().unwrap_or_else(|e| e.into_inner());
    match *mode {
        Mode::Unset => {
            *mode = Mode::Default;
            false
        }
        Mode::LoaderFree => true,
        Mode::Default => false,
    }
}

#[cfg(all(test, target_os = "linux"))]
#[path = "linux_vulkan_direct/tests.rs"]
mod tests;
