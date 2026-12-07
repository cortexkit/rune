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
            wgpu::Features::PIPELINE_CACHE,
        ).expect("build a Vulkan device with explicit cache capability");
        assert!(
            gpu.device
                .features()
                .contains(wgpu::Features::PIPELINE_CACHE),
            "the test driver must support pipeline caching to exercise Rune's guard",
        );
        assert!(
            gpu.pipeline_cache().is_none(),
            "loader-free Vulkan created a pipeline cache"
        );
        assert_eq!(gpu.adapter.get_info().backend, wgpu::Backend::Vulkan);
        assert_no_loader(&std::fs::read_to_string("/proc/self/maps").unwrap());
        gpu.flush_pipeline_cache();
        return;
    }
    let late = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--check-late-call")
        .status()
        .unwrap();
    assert!(late.success(), "late opt-in case failed: {late}");
    let cache = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--check-pipeline-cache")
        .env("RUNE_PIPELINE_CACHE", "on")
        .env("RUNE_GPU_BACKEND", "gl")
        .status()
        .unwrap();
    assert!(
        cache.success(),
        "loader-free pipeline cache case failed: {cache}"
    );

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
