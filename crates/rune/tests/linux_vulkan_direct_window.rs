//! Run with Xvfb and the system lavapipe ICD installed. Keep main on the event-loop thread.

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn main() {
    if rune::env::var("RUNE_TEST_LINUX_VULKAN_DIRECT").as_deref() != Some("1") {
        println!("skipped: use Xvfb, lavapipe and RUNE_TEST_LINUX_VULKAN_DIRECT=1");
        return;
    }

    // Use a fresh process for the late-call case so it cannot change the render test's mode.
    if std::env::args_os().any(|arg| arg == "--check-late-call") {
        let _app = app();
        assert_eq!(
            rune::use_linux_vulkan_without_loader(),
            Err(rune::LinuxVulkanDirectError::AlreadyStarted)
        );
        return;
    }
    if std::env::args_os().any(|arg| arg == "--check-pipeline-cache") {
        rune::use_linux_vulkan_without_loader().unwrap();
        let gpu = rune::Gpu::try_with_features(
            rune::Gpu::try_instance().unwrap(),
            None,
            rune_gpu::Features::PIPELINE_CACHE,
        )
        .expect("build a Vulkan device with explicit cache capability");
        assert!(
            gpu.device
                .features()
                .contains(rune_gpu::Features::PIPELINE_CACHE),
            "the test driver must support pipeline caching to exercise Rune's guard",
        );
        assert!(
            gpu.pipeline_cache().is_none(),
            "loader-free Vulkan created a pipeline cache"
        );
        assert_eq!(gpu.adapter.get_info().backend, rune_gpu::Backend::Vulkan);
        assert_no_loader(&std::fs::read_to_string("/proc/self/maps").unwrap());
        gpu.flush_pipeline_cache();
        return;
    }
    if std::env::args_os().any(|arg| arg == "--check-window") {
        draw_window();
        return;
    }
    let late = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--check-late-call")
        .status()
        .unwrap();
    assert!(late.success(), "late opt-in case failed: {late}");
    let trap = Trap::new();
    let cache = trap
        .command()
        .arg("--check-pipeline-cache")
        .env("RUNE_PIPELINE_CACHE", "on")
        .env("RUNE_GPU_BACKEND", "gl")
        .status()
        .unwrap();
    assert!(
        cache.success(),
        "loader-free pipeline cache case failed: {cache}"
    );
    let window = trap.command().arg("--check-window").status().unwrap();
    assert!(window.success(), "loader-free window case failed: {window}");
    assert!(
        !trap.marker.exists(),
        "Rune opened libvulkan or a per-user ICD"
    );
}

#[cfg(target_os = "linux")]
fn draw_window() {
    // A loader mapped before window startup would already violate the test's premise.
    assert_no_loader(&std::fs::read_to_string("/proc/self/maps").unwrap());
    rune::use_linux_vulkan_without_loader().unwrap();
    assert_eq!(
        rune::use_linux_vulkan_without_loader(),
        Err(rune::LinuxVulkanDirectError::AlreadyEnabled)
    );
    // Let try_run return so the test checks that the frame callback actually ran.
    rune::orderly_exit();
    let app = app().args([]);
    let handle = app.handle();
    let drew = std::rc::Rc::new(std::cell::Cell::new(false));
    let marked = drew.clone();
    app.on_frame_drawn(move |_| {
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
        assert_no_loader(&maps);
        assert!(
            mapped_names(&maps).any(|name| name == "libvulkan_lvp.so"),
            "lavapipe ICD was not mapped while drawing"
        );
        marked.set(true);
        handle.quit();
    })
    .try_run()
    .expect("Rune must open its window and draw with the system lavapipe ICD");
    assert!(drew.get(), "the event loop exited before the first frame");
    println!("passed: drew a Rune window frame with lavapipe mapped and no libvulkan loader");
}

/// Both libraries leave evidence from a constructor, even if a failed probe unmaps them.
#[cfg(target_os = "linux")]
struct Trap {
    root: std::path::PathBuf,
    marker: std::path::PathBuf,
    icd: std::path::PathBuf,
}

#[cfg(target_os = "linux")]
impl Trap {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("rune-vulkan-trap-{}", std::process::id()));
        let dir = root.join("vulkan/icd.d");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let found = Self {
            marker: root.join("probe-opened"),
            icd: dir.join("untrusted_icd.json"),
            root,
        };
        let fake_loader = found.root.join("libvulkan.so.1");
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/linux_vulkan_direct/probe.c");
        let compile = std::process::Command::new("cc")
            .args(["-shared", "-fPIC", "-o"])
            .arg(&fake_loader)
            .arg(source)
            .status()
            .expect("build the library-open probe with cc");
        assert!(
            compile.success(),
            "could not build the library-open probe: {compile}"
        );
        std::fs::copy(&fake_loader, found.root.join("libvulkan.so")).unwrap();
        std::fs::copy(&fake_loader, dir.join("untrusted_icd.so")).unwrap();
        std::fs::write(&found.icd,
            r#"{"file_format_version":"1.0.0","ICD":{"library_path":"./untrusted_icd.so","api_version":"1.3.0"}}"#,
        ).unwrap();
        found
    }

    fn command(&self) -> std::process::Command {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .env("RUNE_TEST_LIBRARY_PROBE", &self.marker)
            .env("LD_LIBRARY_PATH", &self.root)
            .env("XDG_DATA_HOME", &self.root)
            .env("VK_DRIVER_FILES", &self.icd)
            .env("VK_ICD_FILENAMES", &self.icd);
        command
    }
}

#[cfg(target_os = "linux")]
impl Drop for Trap {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[cfg(target_os = "linux")]
fn app() -> rune::App<()> {
    rune::App::new(rune::AppSpec::new(
        "Loader-free Vulkan",
        (96.0, 72.0),
        || (),
        |_, _| rune::el(),
    ))
}

#[cfg(target_os = "linux")]
fn mapped_names(maps: &str) -> impl Iterator<Item = &str> {
    maps.lines()
        .filter_map(|line| line.split_whitespace().nth(5))
        .filter_map(|path| std::path::Path::new(path).file_name()?.to_str())
}

#[cfg(target_os = "linux")]
fn assert_no_loader(maps: &str) {
    assert!(
        !mapped_names(maps).any(|name| name == "libvulkan.so" || name.starts_with("libvulkan.so.")),
        "libvulkan loader is mapped",
    );
}
