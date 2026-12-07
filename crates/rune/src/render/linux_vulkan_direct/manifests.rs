//! System-only Vulkan ICD discovery for the loader-free instance path.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::render::vulkan_icd::discovery::{
    self as vulkan_icd, MAX_CANDIDATE_LIBS, MAX_DIR_ENTRIES_PER_DIR, MAX_MANIFEST_BYTES, MAX_MANIFEST_FILES,
    ParsedManifest,
};

pub(super) struct Driver {
    pub library: PathBuf,
    pub compositor_driver: bool,
}

struct SystemPaths<'a> {
    manifests: &'a [PathBuf],
    libraries: &'a [PathBuf],
    #[cfg(test)]
    trust_root: &'a Path,
    #[cfg(test)]
    owner: u32,
}

pub(super) fn drivers(prefixes: &[&str]) -> Result<Vec<Driver>, String> {
    SystemPaths {
        manifests: &["/usr/share/vulkan/icd.d".into(), "/etc/vulkan/icd.d".into()],
        libraries: &[
            "/usr/lib".into(),
            "/usr/lib64".into(),
            "/lib".into(),
            "/lib64".into(),
        ],
        #[cfg(test)]
        trust_root: Path::new("/"),
        #[cfg(test)]
        owner: 0,
    }
    .scan(prefixes)
}

impl SystemPaths<'_> {
    fn scan(&self, prefixes: &[&str]) -> Result<Vec<Driver>, String> {
        let mut manifests = Vec::new();
        for dir in self.manifests {
            if !self.trusted(dir, false) {
                continue;
            }
            let Ok(entries) = fs::read_dir(dir) else {
                continue;
            };
            let mut files: Vec<_> = entries
                .take(MAX_DIR_ENTRIES_PER_DIR)
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let name = entry.file_name();
                    let name = name.to_str()?;
                    name.ends_with(".json").then(|| {
                        let matches = prefixes.iter().any(|prefix| name.starts_with(prefix));
                        (!matches, entry.path())
                    })
                })
                .collect();
            files.sort_unstable();
            manifests.extend(files.into_iter().map(|(other, path)| (other, path, dir)));
        }
        // If a host exceeds the discovery bound, inspect its compositor's drivers first.
        manifests.sort_by_key(|(other, _, _)| *other);
        let width = if cfg!(target_pointer_width = "64") {
            "64"
        } else {
            "32"
        };
        let mut drivers: Vec<Driver> = Vec::new();
        let mut found_trusted_manifest = false;
        let mut rejected = Vec::new();
        for (other, manifest, dir) in manifests.into_iter().take(MAX_MANIFEST_FILES) {
            if !self.trusted(&manifest, true) {
                continue;
            }
            found_trusted_manifest = true;
            let Some(bytes) = vulkan_icd::read_bounded_manifest(&manifest) else {
                rejected.push(format!(
                    "{}: unreadable or larger than {MAX_MANIFEST_BYTES} bytes",
                    manifest.display()
                ));
                continue;
            };
            match vulkan_icd::parse_manifest_json(&bytes, Path::new(""), width) {
                ParsedManifest::Library(name) => {
                    if let Some(library) = self.resolve(&name, dir) {
                        if !drivers.iter().any(|driver| driver.library == library) {
                            drivers.push(Driver {
                                library,
                                compositor_driver: !other,
                            });
                        }
                    } else {
                        rejected.push(format!(
                            "{}: no trusted system library for {}",
                            manifest.display(),
                            name.display()
                        ));
                    }
                }
                ParsedManifest::Skip => {}
                ParsedManifest::Invalid => {
                    rejected.push(format!("{}: invalid manifest", manifest.display()))
                }
            }
            if drivers.len() >= MAX_CANDIDATE_LIBS {
                break;
            }
        }
        if !found_trusted_manifest {
            return Err("no root-owned driver manifest in /usr/share/vulkan/icd.d or /etc/vulkan/icd.d (writable paths are not trusted)".into());
        }
        if drivers.is_empty() {
            return Err(format!(
                "no applicable manifest with a trusted system ICD library{}",
                details(&rejected)
            ));
        }
        Ok(drivers)
    }

    fn resolve(&self, name: &Path, manifest_dir: &Path) -> Option<PathBuf> {
        if name.is_absolute() {
            return self.trusted_library(name);
        }
        if name.as_os_str().as_encoded_bytes().contains(&b'/') {
            return self.trusted_library(&manifest_dir.join(name));
        }
        let multiarch = vulkan_icd::flatpak_gl_arch_triple(std::env::consts::ARCH);
        self.libraries.iter().find_map(|dir| {
            self.trusted_library(&dir.join(name))
                .or_else(|| self.trusted_library(&dir.join(multiarch?).join(name)))
        })
    }

    fn trusted_library(&self, path: &Path) -> Option<PathBuf> {
        let path = path.canonicalize().ok()?;
        // A system manifest must not point at the loader itself, even via a symlink.
        let name = path.file_name()?.as_encoded_bytes();
        if name == b"libvulkan.so" || name.starts_with(b"libvulkan.so.") {
            return None;
        }
        (self.libraries.iter().any(|base| path.starts_with(base)) && self.trusted(&path, true))
            .then_some(path)
    }

    fn trusted(&self, path: &Path, file: bool) -> bool {
        #[cfg(not(test))]
        let (root, owner) = (Path::new("/"), 0);
        #[cfg(test)]
        let (root, owner) = (self.trust_root, self.owner);
        if !path.starts_with(root) {
            return false;
        }
        let chain: Vec<_> = path
            .ancestors()
            .take_while(|p| p.starts_with(root))
            .collect();
        // Establish that each parent is trusted before accessing its child. Manifests may not
        // be symlinks; libraries use this check on the canonical path that will be opened.
        chain.into_iter().rev().all(|part| {
            fs::symlink_metadata(part).is_ok_and(|metadata| {
                metadata.uid() == owner
                    && metadata.mode() & 0o022 == 0
                    && if file && part == path {
                        metadata.is_file()
                    } else {
                        metadata.is_dir()
                    }
            })
        })
    }
}

pub(super) fn details(reasons: &[String]) -> String {
    if reasons.is_empty() {
        String::new()
    } else {
        format!(": {}", reasons.join("; "))
    }
}

#[cfg(test)]
#[path = "manifests_tests.rs"]
mod tests;
