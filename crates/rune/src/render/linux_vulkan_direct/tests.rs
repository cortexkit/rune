use std::path::Path;

#[test]
fn native_vulkan_instance_creation_stays_behind_the_mode_gate() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let device = std::fs::read_to_string(src.join("render/device.rs")).unwrap();
    let factory = device.split_once("fn wgpu_instance_on(").unwrap().1;
    let (entry, legacy) = factory.split_once("fn new_wgpu_instance(").unwrap();
    let gate = entry
        .find("return super::linux_vulkan_direct::wgpu_instance();")
        .unwrap();
    assert!(gate < entry.find("Self::new_wgpu_instance(").unwrap());

    fn scan(base: &Path, path: &Path) {
        for item in std::fs::read_dir(path).unwrap() {
            let path = item.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap();
            if name == "tests" || name == "tests.rs" || name.ends_with("_tests.rs") {
                continue;
            }
            if path.is_dir() {
                scan(base, &path);
                continue;
            }
            if !name.ends_with(".rs") {
                continue;
            }
            let file = std::fs::read_to_string(&path).unwrap();
            let relative = path.strip_prefix(base).unwrap().to_str().unwrap();
            for line in file
                .lines()
                .map(str::trim)
                .filter(|line| !line.starts_with("//"))
            {
                if line.contains("wgpu::Instance::new(") {
                    // Legacy constructors reached only after the factory's mode gate, two
                    // wasm-only constructors, a Windows-only HWND swapchain, and a test-only
                    // NOOP instance.
                    let hwnd_only = relative == "render/device/policy.rs"
                        && file.contains("#[cfg(target_os = \"windows\")]\n    pub(crate) fn wgpu_dx12_hwnd_instance(")
                        && file.matches("wgpu::Instance::new(").count() == 1;
                    assert!(
                        hwnd_only || matches!(relative, "render/device.rs" | "render/vulkan_icd.rs" | "platform/web/gpu.rs"),
                        "unexpected instance constructor in {relative}: {line}"
                    );
                }
                if line.contains("create_linux_instance(") {
                    assert!(
                        matches!(relative, "render/device.rs" | "render/vulkan_icd.rs"),
                        "legacy Vulkan instance call bypasses the mode gate in {relative}: {line}"
                    );
                }
                assert!(
                    !line.contains("Entry::load(") && !line.contains("Entry::load_from("),
                    "loader entry in {relative}: {line}"
                );
            }
        }
    }

    scan(&src, &src);
    assert_eq!(entry.matches("Self::new_wgpu_instance(").count(), 2);
    assert_eq!(legacy.matches("wgpu::Instance::new(").count(), 2);
    assert_eq!(device.matches("wgpu::Instance::new(").count(), 3);
    assert_eq!(
        device
            .matches("super::vulkan_icd::create_linux_instance(")
            .count(),
        1
    );
}
