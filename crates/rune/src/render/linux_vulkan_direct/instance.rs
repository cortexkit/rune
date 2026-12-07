//! Vulkan HAL instances backed by a single trusted ICD, without a loader or layers.

#![allow(unsafe_code)]

use ash::{Entry, StaticFn, khr, vk};
use std::ffi::CStr;
use std::path::Path;
use wgpu::hal::{api::Vulkan, vulkan};

use super::manifests;
use crate::{gpu::pick, render::vulkan_icd};

pub(super) fn create() -> Result<wgpu::Instance, String> {
    let session = Session::current();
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
            let score = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN))
                .iter()
                .map(|adapter| {
                    let info = adapter.get_info();
                    let matches = if pci.is_some() {
                        vulkan_icd::direct_adapters_match(pci, std::slice::from_ref(&info))
                    } else {
                        driver.compositor_driver && info.device_type != wgpu::DeviceType::Cpu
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
            session.name(),
            manifests::details(&rejected)
        )
    })
}

#[derive(Clone, Copy)]
enum Session {
    X11,
    Wayland,
    Headless,
}

impl Session {
    fn current() -> Self {
        let set = |key| rune_core::env::var(key).is_some_and(|value| !value.is_empty());
        // Match winit's preference for Wayland in a session that also has XWayland.
        if set("WAYLAND_DISPLAY") || set("WAYLAND_SOCKET") {
            Self::Wayland
        } else if set("DISPLAY") {
            Self::X11
        } else {
            Self::Headless
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::X11 => "X11",
            Self::Wayland => "Wayland",
            Self::Headless => "Linux",
        }
    }

    fn has_extensions(self, extensions: &[&CStr]) -> bool {
        extensions.contains(&khr::surface::NAME)
            && match self {
                // Rune's winit windows use Xlib; its XWayland overlays use XCB when available.
                Self::X11 => extensions.contains(&khr::xlib_surface::NAME),
                Self::Wayland => extensions.contains(&khr::wayland_surface::NAME),
                Self::Headless => [
                    khr::xlib_surface::NAME,
                    khr::xcb_surface::NAME,
                    khr::wayland_surface::NAME,
                ]
                .iter()
                .any(|extension| extensions.contains(extension)),
            }
    }
}

type Negotiate = unsafe extern "system" fn(*mut u32) -> vk::Result;

fn negotiate(
    library: &libloading::Library,
    gipa: vk::PFN_vkGetInstanceProcAddr,
) -> Result<(), String> {
    // SAFETY: These names and signatures are specified by the Vulkan ICD interface; the library
    // was opened from a trusted path and remains live throughout negotiation.
    let negotiate = unsafe {
        library
            .get::<Negotiate>(c"vk_icdNegotiateLoaderICDInterfaceVersion".to_bytes_with_nul())
            .map(|symbol| *symbol)
            .ok()
            .or_else(|| {
                let address = gipa(
                    vk::Instance::null(),
                    c"vk_icdNegotiateLoaderICDInterfaceVersion".as_ptr(),
                )?;
                Some(std::mem::transmute::<unsafe extern "system" fn(), Negotiate>(address))
            })
    }
    .ok_or("no ICD interface negotiation entry point")?;
    let mut version = 7;
    // SAFETY: `version` is a writable u32 and the function was resolved with the ICD ABI above.
    let result = unsafe { negotiate(&mut version) };
    if result != vk::Result::SUCCESS || !(3..=7).contains(&version) {
        return Err(format!(
            "ICD interface negotiation failed ({result:?}, interface {version}; need 3–7)"
        ));
    }
    Ok(())
}

struct OwnedInstance {
    raw: ash::Instance,
    _library: libloading::Library,
}

impl Drop for OwnedInstance {
    fn drop(&mut self) {
        // SAFETY: HAL has dropped all dependent objects before running the drop callback. The
        // destroy function was checked through the ICD's GIPA and the library is still live.
        unsafe { self.raw.destroy_instance(None) };
    }
}

fn open(path: &Path, session: Session) -> Result<wgpu::Instance, String> {
    // SAFETY: Discovery produced a canonical, root-owned system ICD path whose ancestry cannot
    // be replaced by an unprivileged user. No linker search is used for this library itself.
    let library = unsafe { libloading::Library::new(path) }.map_err(|error| error.to_string())?;
    // SAFETY: This is the Vulkan ICD's ABI entry point; `library` keeps the symbol live.
    let gipa =
        unsafe { library.get::<vk::PFN_vkGetInstanceProcAddr>(b"vk_icdGetInstanceProcAddr\0") }
            .map(|gipa| *gipa)
            .map_err(|error| error.to_string())?;
    negotiate(&library, gipa)?;

    for name in [
        c"vkCreateInstance",
        c"vkEnumerateInstanceExtensionProperties",
    ] {
        // SAFETY: These are global commands queried with a null instance as defined by the ABI.
        if unsafe { gipa(vk::Instance::null(), name.as_ptr()) }.is_none() {
            return Err(format!("missing ICD command {}", name.to_string_lossy()));
        }
    }
    // SAFETY: The ICD implements the Vulkan entry table, and the library will outlive every
    // `Entry` and `Instance` function call. Ash installs stubs for absent, unused commands.
    let entry = unsafe {
        Entry::from_static_fn(StaticFn {
            get_instance_proc_addr: gipa,
        })
    };
    // SAFETY: The optional global version query uses the live ICD's entry table.
    let version = unsafe { entry.try_enumerate_instance_version() }
        .map_err(|error| format!("vkEnumerateInstanceVersion: {error:?}"))?
        .unwrap_or(vk::API_VERSION_1_0)
        .min(vk::API_VERSION_1_3);
    let flags = wgpu::InstanceFlags::empty();
    let extensions = vulkan::Instance::desired_extensions(&entry, version, flags)
        .map_err(|error| error.to_string())?;
    if !session.has_extensions(&extensions) {
        return Err(format!("missing {} surface extensions", session.name()));
    }
    let names: Vec<_> = extensions.iter().map(|name| name.as_ptr()).collect();
    let app = vk::ApplicationInfo::default()
        .application_name(c"rune")
        .api_version(version);
    let desc = vk::InstanceCreateInfo::default()
        .application_info(&app)
        .enabled_extension_names(&names);
    // SAFETY: All pointers refer to live local data; the extensions and API version came from
    // this ICD. The create info has no layers, debug messenger, or loader-specific pNext.
    let raw = unsafe { entry.create_instance(&desc, None) }
        .map_err(|error| format!("vkCreateInstance: {error:?}"))?;
    // SAFETY: `raw` was created by this GIPA and its library is still loaded.
    if unsafe { gipa(raw.handle(), c"vkDestroyInstance".as_ptr()) }.is_none() {
        // A broken ICD that cannot destroy its instance must remain mapped while it is live.
        std::mem::forget(library);
        return Err("missing ICD command vkDestroyInstance".into());
    }
    let owned = OwnedInstance {
        raw,
        _library: library,
    };
    check_surface_commands(gipa, owned.raw.handle(), &extensions)?;
    // SAFETY: The raw instance was created by this entry with exactly these extensions, version
    // and flags. The drop callback owns the ICD and destroys the instance before unloading it.
    let hal = unsafe {
        vulkan::Instance::from_raw(
            entry,
            owned.raw.clone(),
            version,
            0,
            None,
            extensions,
            flags,
            Default::default(),
            false,
            Some(Box::new(move || drop(owned))),
        )
    }
    .map_err(|error| error.to_string())?;
    // SAFETY: `hal` is a valid, owned Vulkan HAL instance created above.
    Ok(unsafe { wgpu::Instance::from_hal::<Vulkan>(hal) })
}

fn check_surface_commands(
    gipa: vk::PFN_vkGetInstanceProcAddr,
    handle: vk::Instance,
    extensions: &[&CStr],
) -> Result<(), String> {
    let check = |name: &CStr| {
        // SAFETY: This handle is live and was created by the entry whose GIPA is queried.
        if unsafe { gipa(handle, name.as_ptr()) }.is_none() {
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
    // HAL can call any of the advertised surface extensions. Reject a driver whose dispatch
    // cannot serve one it advertises, rather than letting an ash missing-function stub run.
    for (extension, create, support) in [
        (
            khr::xlib_surface::NAME,
            c"vkCreateXlibSurfaceKHR",
            c"vkGetPhysicalDeviceXlibPresentationSupportKHR",
        ),
        (
            khr::xcb_surface::NAME,
            c"vkCreateXcbSurfaceKHR",
            c"vkGetPhysicalDeviceXcbPresentationSupportKHR",
        ),
        (
            khr::wayland_surface::NAME,
            c"vkCreateWaylandSurfaceKHR",
            c"vkGetPhysicalDeviceWaylandPresentationSupportKHR",
        ),
    ] {
        if extensions.contains(&extension) {
            check(create)?;
            check(support)?;
        }
    }
    Ok(())
}
