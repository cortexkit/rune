use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture {
    root: PathBuf,
    manifests: [PathBuf; 1],
    libraries: [PathBuf; 1],
    owner: u32,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "rune-system-icds-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let root = root.canonicalize().unwrap();
        let manifests = [root.join("share/vulkan/icd.d")];
        let libraries = [root.join("lib")];
        for dir in [&manifests[0], &libraries[0]] {
            fs::create_dir_all(dir).unwrap();
        }
        let owner = fs::metadata(&root).unwrap().uid();
        Self {
            root,
            manifests,
            libraries,
            owner,
        }
    }

    fn paths(&self) -> SystemPaths<'_> {
        SystemPaths {
            manifests: &self.manifests,
            libraries: &self.libraries,
            trust_root: &self.root,
            owner: self.owner,
        }
    }

    fn write_manifest(&self, name: &str) -> PathBuf {
        let path = self.manifests[0].join("sample_icd.json");
        assert!(!name.chars().any(char::is_control));
        let name = name.replace('\\', "\\\\").replace('"', "\\\"");
        fs::write(&path, format!(r#"{{"ICD":{{"library_path":"{name}"}}}}"#)).unwrap();
        path
    }

    fn scan(&self) -> Result<Vec<Driver>, String> {
        self.paths().scan(&[])
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn rejects_manifest_with_wrong_owner() {
    let fixture = Fixture::new();
    let manifest = fixture.write_manifest("libexample.so");
    let status = fixture.paths();
    assert!(status.trusted(&manifest, true));
    if fixture.owner == 0 {
        std::os::unix::fs::chown(&manifest, Some(65534), None).unwrap();
        assert!(
            fixture
                .scan()
                .err()
                .unwrap()
                .contains("no root-owned driver manifest")
        );
    } else {
        assert!(!SystemPaths { owner: 0, ..status }.trusted(&manifest, true));
    }
}

#[test]
fn rejects_group_writable_manifest_parent() {
    let fixture = Fixture::new();
    let library = fixture.libraries[0].join("libexample.so");
    fs::write(&library, []).unwrap();
    fixture.write_manifest(library.to_str().unwrap());
    assert_eq!(fixture.scan().unwrap()[0].library, library);
    let parent = fixture.manifests[0].parent().unwrap();
    fs::set_permissions(parent, fs::Permissions::from_mode(0o775)).unwrap();
    assert!(
        fixture
            .scan()
            .err()
            .unwrap()
            .contains("no root-owned driver manifest")
    );
}

#[test]
fn rejects_library_symlink_outside_system_paths() {
    let fixture = Fixture::new();
    let outside = fixture.root.join("lib-other");
    fs::create_dir(&outside).unwrap();
    let target = outside.join("libexample.so");
    fs::write(&target, []).unwrap();
    let link = fixture.libraries[0].join("libexample.so");
    symlink(target, &link).unwrap();
    fixture.write_manifest(link.to_str().unwrap());
    assert!(
        fixture
            .scan()
            .err()
            .unwrap()
            .contains("no trusted system library")
    );
}

#[test]
fn rejects_a_manifest_pointing_to_the_loader_itself() {
    let fixture = Fixture::new();
    let dir = &fixture.libraries[0];
    fs::write(dir.join("libvulkan.so.1.0"), []).unwrap();
    symlink("libvulkan.so.1.0", dir.join("libexample.so")).unwrap();
    fixture.write_manifest("libexample.so");
    assert!(
        fixture
            .scan()
            .err()
            .unwrap()
            .contains("no trusted system library")
    );
}

#[test]
fn bare_name_resolves_to_canonical_multiarch_path() {
    let fixture = Fixture::new();
    let libdir = fixture.libraries[0]
        .join(vulkan_icd::flatpak_gl_arch_triple(std::env::consts::ARCH).unwrap_or(""));
    fs::create_dir_all(&libdir).unwrap();
    let library = libdir.join("libexample.so.1");
    fs::write(&library, []).unwrap();
    symlink("libexample.so.1", libdir.join("libexample.so")).unwrap();
    fixture.write_manifest("libexample.so");
    assert_eq!(fixture.scan().unwrap()[0].library, library);
}

#[test]
fn relative_name_resolves_from_the_manifest() {
    let fixture = Fixture::new();
    let library = fixture.libraries[0].join("libexample.so");
    fs::write(&library, []).unwrap();
    fixture.write_manifest("../../../lib/libexample.so");
    assert_eq!(fixture.scan().unwrap()[0].library, library);
}

#[test]
fn rejects_oversized_manifest_before_using_its_library() {
    let fixture = Fixture::new();
    fs::write(fixture.libraries[0].join("libexample.so"), []).unwrap();
    let manifest = fixture.write_manifest("libexample.so");
    let mut bytes = fs::read(&manifest).unwrap();
    // The full content is valid JSON and the library is trusted: the byte limit must reject it.
    bytes.resize(MAX_MANIFEST_BYTES as usize + 1, b' ');
    fs::write(manifest, bytes).unwrap();
    assert!(fixture.scan().err().unwrap().contains("larger than"));
}
