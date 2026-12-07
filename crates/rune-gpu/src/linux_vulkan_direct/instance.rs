//! Loader-free native Vulkan instances backed by one trusted installable client driver (ICD).

#![allow(unsafe_code)]

use std::ffi::CStr;
use std::path::Path;

use super::manifests;
use crate::pick::{
    self,
    vulkan_icd::{self, DisplaySession},
};
use crate::vulkan::{VulkanInstance, instance::VulkanInstanceShared, vk_ffi as vk};

pub(crate) fn create() -> Result<VulkanInstance, String> {
    let session = vulkan_icd::select_display_session(rune_core::env::var_os);
    let compositor = pick::compositor_device();
    let pci = compositor.as_ref().and_then(|device| device.pci.as_deref());
    let prefixes = compositor
        .as_ref()
        .and_then(|device| device.driver.as_deref())
        .and_then(vulkan_icd::discovery::icd_prefixes)
        .unwrap_or_default();
    let drivers =
        manifests::drivers(prefixes).map_err(|why| format!("loader-free Vulkan: {why}"))?;
    let mut best = None;
    let mut rejected = Vec::new();
    for driver in drivers {
        let candidate = open(&driver.library, session).and_then(|instance| {
            let score = instance
                .enumerate_adapters()
                .map_err(|why| why.to_string())?
                .iter()
                .map(|adapter| {
                    let info = adapter.get_info();
                    let matches = if pci.is_some() {
                        vulkan_icd::direct_adapters_match(pci, std::slice::from_ref(&info))
                    } else {
                        driver.compositor_driver && info.device_type != crate::DeviceType::Cpu
                    };
                    (!matches, pick::power_rank(info.device_type))
                })
                .min()
                .ok_or("no usable Vulkan adapter")?;
            Ok((score, instance))
        });
        match candidate {
            Ok((score, instance)) if best.as_ref().is_none_or(|(rank, _)| score < *rank) => {
                best = Some((score, instance));
            }
            Ok(_) => {}
            Err(error) => rejected.push(format!("{}: {error}", driver.library.display())),
        }
    }
    best.map(|(_, instance)| instance).ok_or_else(|| {
        format!(
            "loader-free Vulkan: no system ICD with usable {} window surfaces and adapters{}",
            session_name(session),
            manifests::details(&rejected)
        )
    })
}

pub(crate) fn session_name(session: DisplaySession) -> &'static str {
    match session {
        DisplaySession::X11 => "X11",
        DisplaySession::Wayland => "Wayland",
        DisplaySession::None => "Linux",
    }
}

pub(crate) fn has_surface_extensions(session: DisplaySession, extensions: &[&CStr]) -> bool {
    extensions.contains(&vk::KHR_SURFACE_NAME)
        && match session {
            // Rune's native X11 windows use XCB, while Xlib targets remain supported.
            DisplaySession::X11 => extensions.contains(&vk::KHR_XCB_SURFACE_NAME),
            DisplaySession::Wayland => extensions.contains(&vk::KHR_WAYLAND_SURFACE_NAME),
            DisplaySession::None => [
                vk::KHR_XLIB_SURFACE_NAME,
                vk::KHR_XCB_SURFACE_NAME,
                vk::KHR_WAYLAND_SURFACE_NAME,
            ]
            .iter()
            .any(|extension| extensions.contains(extension)),
        }
}

type Negotiate = unsafe extern "system" fn(*mut u32) -> vk::Result;

fn negotiate(library: &vk::DynLib, gipa: vk::PFN_vkGetInstanceProcAddr) -> Result<(), String> {
    let name = c"vk_icdNegotiateLoaderICDInterfaceVersion";
    // SAFETY: These names and signatures are specified by the Vulkan ICD interface; the library
    // was opened from a trusted path and remains live throughout negotiation.
    let negotiate = unsafe {
        library
            .sym(name)
            .map(|symbol| std::mem::transmute::<*mut std::ffi::c_void, Negotiate>(symbol))
            .or_else(|| {
                let address = gipa(vk::InstanceHandle::null(), name.as_ptr())?;
                Some(std::mem::transmute::<unsafe extern "system" fn(), Negotiate>(address))
            })
    }
    .ok_or("no ICD interface negotiation entry point")?;
    let mut version = 7;
    // SAFETY: `version` is writable and the function was resolved with the ICD ABI above.
    let result = unsafe { negotiate(&mut version) };
    if result != vk::Result::SUCCESS || !(3..=7).contains(&version) {
        return Err(format!(
            "ICD interface negotiation failed ({result:?}, interface {version}; need 3–7)"
        ));
    }
    Ok(())
}

fn open(path: &Path, session: DisplaySession) -> Result<VulkanInstance, String> {
    let name = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())
        .map_err(|error| error.to_string())?;
    // SAFETY: Discovery produced a canonical, root-owned Vulkan driver path whose ancestry cannot
    // be replaced by an unprivileged user. No linker search is used for this library itself.
    // Keep driver code mapped for process-exit callbacks and TLS destructors.
    let library = unsafe {
        vk::DynLib::open(
            &name,
            libc::RTLD_NOW | libc::RTLD_LOCAL | libc::RTLD_NODELETE,
        )
    }
    .ok_or("could not open trusted ICD")?;
    // SAFETY: This is the Vulkan ICD's ABI entry point; `library` keeps the symbol live.
    let gipa = unsafe { library.sym(c"vk_icdGetInstanceProcAddr") }
        .ok_or("missing vk_icdGetInstanceProcAddr")?;
    // SAFETY: `gipa` is the symbol whose signature is prescribed by the Vulkan ICD ABI.
    let gipa: vk::PFN_vkGetInstanceProcAddr = unsafe { std::mem::transmute(gipa) };
    negotiate(&library, gipa)?;
    // SAFETY: `gipa` is the negotiated ICD entry point and `entry` takes ownership of the library.
    let entry = unsafe { vk::Entry::from_library(library, gipa) }?;
    VulkanInstance::from_trusted_icd(entry, session)
}

pub(crate) fn check_surface_commands(instance: &VulkanInstanceShared) -> Result<(), String> {
    let gipa = instance.entry.get_instance_proc_addr();
    let check = |name: &CStr| {
        // SAFETY: This handle is live and was created by the entry whose GIPA is queried.
        if unsafe { gipa(instance.raw.handle(), name.as_ptr()) }.is_none() {
            Err(format!("missing ICD command {}", name.to_string_lossy()))
        } else {
            Ok(())
        }
    };
    for name in [
        c"vkDestroySurfaceKHR",
        c"vkGetPhysicalDeviceSurfaceSupportKHR",
        c"vkGetPhysicalDeviceSurfaceCapabilitiesKHR",
        c"vkGetPhysicalDeviceSurfaceFormatsKHR",
        c"vkGetPhysicalDeviceSurfacePresentModesKHR",
    ] {
        check(name)?;
    }
    for (extension, create, support) in [
        (
            vk::KHR_XLIB_SURFACE_NAME,
            c"vkCreateXlibSurfaceKHR",
            c"vkGetPhysicalDeviceXlibPresentationSupportKHR",
        ),
        (
            vk::KHR_XCB_SURFACE_NAME,
            c"vkCreateXcbSurfaceKHR",
            c"vkGetPhysicalDeviceXcbPresentationSupportKHR",
        ),
        (
            vk::KHR_WAYLAND_SURFACE_NAME,
            c"vkCreateWaylandSurfaceKHR",
            c"vkGetPhysicalDeviceWaylandPresentationSupportKHR",
        ),
    ] {
        if instance.enabled_extensions.contains(&extension) {
            check(create)?;
            check(support)?;
        }
    }
    Ok(())
}
