//! Process-wide opt-in to constructing Vulkan instances directly from system drivers.

#[cfg(all(target_os = "linux", feature = "linux-vulkan-direct"))]
pub(crate) mod instance;
#[cfg(all(target_os = "linux", feature = "linux-vulkan-direct"))]
mod manifests;
#[cfg(all(target_os = "linux", feature = "linux-vulkan-direct"))]
pub(crate) use instance::create;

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
/// Call exactly once, before creating the first Rune app or initializing any Rune GPU
/// (including GPU warmup). Rune does not look up Vulkan layers or use another backend in this
/// mode. GPU initialization fails if no trusted system driver can serve the session. This is a
/// no-op on other platforms. It fixes Rune's choice of Vulkan entry point, not what the system
/// driver, dynamic linker or app-owned dependencies may load in the process.
///
/// Linux windows start on Vulkan in this mode rather than starting on the CPU and handing off
/// later. Rune does not create or use its persistent Vulkan pipeline cache in this mode.
/// To disable vendor shader disk caches, set `MESA_SHADER_CACHE_DISABLE=true` and
/// `__GL_SHADER_DISK_CACHE=0` before any thread exists. Rune does not set either variable.
#[cfg(feature = "linux-vulkan-direct")]
pub fn use_linux_vulkan_without_loader() -> Result<(), LinuxVulkanDirectError> {
    #[cfg(target_os = "linux")]
    {
        let mut mode = MODE.lock().unwrap_or_else(|e| e.into_inner());
        match *mode {
            Mode::Unset => *mode = Mode::LoaderFree,
            Mode::LoaderFree => return Err(LinuxVulkanDirectError::AlreadyEnabled),
            Mode::Default => return Err(LinuxVulkanDirectError::AlreadyStarted),
        }
    }
    Ok(())
}

#[cfg(all(target_os = "linux", feature = "linux-vulkan-direct"))]
enum Mode {
    Unset,
    LoaderFree,
    Default,
}

#[cfg(all(target_os = "linux", feature = "linux-vulkan-direct"))]
static MODE: std::sync::Mutex<Mode> = std::sync::Mutex::new(Mode::Unset);

#[cfg(all(test, target_os = "linux", feature = "linux-vulkan-direct"))]
mod tests {
    #[test]
    fn native_vulkan_instance_creation_stays_behind_the_mode_gate() {
        let native = include_str!("vulkan/instance.rs");
        let (_, stock_entry) = native.split_once("fn new_with_create_inner(").unwrap();
        let (gate, rest) = stock_entry
            .split_once("if crate::linux_vulkan_direct::start() {")
            .unwrap();
        assert!(!gate.contains("vk::Entry::load()"));
        let (refuse, stock_load) = rest.split_once("vk::Entry::load()").unwrap();
        assert!(refuse.contains("return Err(VulkanError::Unsupported("));
        assert!(!stock_load.contains("vk::Entry::load()"));
        let (_, direct) = native.split_once("fn from_trusted_icd(").unwrap();
        assert!(!direct.contains("with_direct_drivers("));
    }
}

/// Whether startup selected trusted system Vulkan drivers, without freezing that choice.
pub fn enabled() -> bool {
    #[cfg(all(target_os = "linux", feature = "linux-vulkan-direct"))]
    return matches!(
        *MODE.lock().unwrap_or_else(|e| e.into_inner()),
        Mode::LoaderFree
    );
    #[cfg(not(all(target_os = "linux", feature = "linux-vulkan-direct")))]
    false
}

/// Freeze the mode before an app, instance or externally supplied GPU can be used.
pub fn start() -> bool {
    #[cfg(all(target_os = "linux", feature = "linux-vulkan-direct"))]
    {
        let mut mode = MODE.lock().unwrap_or_else(|e| e.into_inner());
        match *mode {
            Mode::Unset => *mode = Mode::Default,
            Mode::LoaderFree => return true,
            Mode::Default => {}
        }
    }
    false
}
