//! The cached Oh My Pi release as part of a bundle: the executable at
//! `runtime/omp/omp[.exe]` (role `agent`) and its license texts under `licenses/omp/`.

use std::path::{Path, PathBuf};

use aidex_bundle::{BundleFile, FileRole, LicenseEntry, Target, layout};

use super::{
    fetch::{accept, cache_dir, check},
    lock::{LockedAsset, LockedText, Pinned, RuntimeLock},
};
use crate::error::PackagerError;

/// A release whose files for one target were all found and verified in the cache.
#[derive(Debug)]
pub struct Payload {
    lock: RuntimeLock,
    asset: LockedAsset,
    target: Target,
    dir: PathBuf,
}

impl Payload {
    /// Check the cached files for `target`. Call this before building or writing
    /// anything: a missing or different file then costs nothing.
    pub fn from_cache(
        lock: RuntimeLock,
        target: Target,
        cache: &Path,
    ) -> Result<Self, PackagerError> {
        let asset = lock.asset(target.as_str())?.clone();
        let dir = cache_dir(cache, &lock);
        for pinned in lock.texts().chain([asset.pinned()]) {
            check(&dir, &pinned).map_err(|error| {
                PackagerError::new(format!(
                    "{} {} is not ready in the runtime cache: {error}; run `aidex-packager fetch-runtime --target {target} --cache {}`",
                    lock.component,
                    lock.version,
                    cache.display()
                ))
            })?;
        }
        Ok(Self {
            lock,
            asset,
            target,
            dir,
        })
    }

    pub fn component(&self) -> &str {
        &self.lock.component
    }

    pub fn version(&self) -> &str {
        &self.lock.version
    }

    pub fn executable(&self) -> Pinned<'_> {
        self.asset.pinned()
    }

    /// Bundle path of the executable.
    pub fn executable_path(&self) -> String {
        layout::agent_path(&self.lock.component, self.target)
    }

    /// Every license text with its bundle path; the runtime's own license is among them.
    pub fn texts(&self) -> impl Iterator<Item = (&LockedText, String)> {
        self.lock.licenses.iter().map(|text| {
            let file = text.pinned().file;
            let dir = layout::LICENSES_DIR;
            (text, format!("{dir}/{}/{file}", self.lock.component))
        })
    }

    /// Copy the files into `staging` and describe them for the manifest.
    pub fn add_to(&self, staging: &Path) -> Result<Vec<BundleFile>, PackagerError> {
        let mut files = vec![self.place(
            staging,
            &self.executable(),
            &self.executable_path(),
            FileRole::Agent,
        )?];
        for (text, path) in self.texts() {
            files.push(self.place(staging, &text.pinned(), &path, FileRole::Doc)?);
        }
        Ok(files)
    }

    /// Entries for the manifest's license list.
    pub fn license_entries(&self) -> Vec<LicenseEntry> {
        self.texts()
            .map(|(text, path)| LicenseEntry {
                component: text.component.clone(),
                version: text.version.clone(),
                spdx: text.spdx.clone(),
                source: text.source.clone(),
                path: Some(path),
            })
            .collect()
    }

    /// The copy is hashed again, because the cache could have changed since
    /// [`from_cache`](Self::from_cache) looked at it.
    fn place(
        &self,
        staging: &Path,
        pinned: &Pinned<'_>,
        path: &str,
        role: FileRole,
    ) -> Result<BundleFile, PackagerError> {
        let executable = role == FileRole::Agent;
        let destination = path
            .split('/')
            .fold(staging.to_path_buf(), |path, part| path.join(part));
        crate::build::copy(&self.dir.join(pinned.file), &destination)?;
        set_mode(&destination, executable)?;
        let file = BundleFile::describe(staging, path, role, executable)?;
        accept(pinned, file.size, &file.sha256)?;
        Ok(file)
    }
}

/// Downloads are plain files, so the unpacked bundle needs the mode set explicitly.
fn set_mode(path: &Path, executable: bool) -> Result<(), PackagerError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if executable { 0o755 } else { 0o644 };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).map_err(|error| {
            PackagerError::io(
                format_args!("cannot set the mode of `{}`", path.display()),
                error,
            )
        })
    }
    #[cfg(not(unix))]
    {
        let _ = (path, executable);
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::runtime::lock::tests::sample_lock;
    use std::fs;

    /// Fill `cache` with the files the sample lock pins for `target`.
    pub(crate) fn fill_cache(cache: &Path, target: Target) -> PathBuf {
        let lock = sample_lock();
        let dir = cache_dir(cache, &lock);
        fs::create_dir_all(&dir).unwrap();
        let asset = lock.asset(target.as_str()).unwrap().pinned().file;
        fs::write(dir.join(asset), format!("omp {target}")).unwrap();
        for text in &lock.licenses {
            let contents = format!("text {}", text.component);
            fs::write(dir.join(text.pinned().file), contents).unwrap();
        }
        dir
    }

    pub(crate) fn sample_payload(cache: &Path, target: Target) -> Payload {
        fill_cache(cache, target);
        Payload::from_cache(sample_lock(), target, cache).unwrap()
    }

    #[test]
    fn a_missing_or_changed_cache_file_is_refused_with_the_command_that_fixes_it() {
        type Damage = fn(&Path);
        let cases: [(&str, Damage); 4] = [
            ("omp-linux-x64", |dir| {
                fs::remove_file(dir.join("omp-linux-x64")).unwrap();
            }),
            ("omp-linux-x64", |dir| {
                fs::write(dir.join("omp-linux-x64"), "omp linux-X64").unwrap();
            }),
            ("omp-linux-x64", |dir| {
                fs::write(dir.join("omp-linux-x64"), "short").unwrap();
            }),
            ("LICENSE", |dir| {
                fs::write(dir.join("LICENSE"), "text Omp").unwrap();
            }),
        ];
        for (file, damage) in cases {
            let cache = tempfile::tempdir().unwrap();
            damage(&fill_cache(cache.path(), Target::LinuxX64));
            let error = Payload::from_cache(sample_lock(), Target::LinuxX64, cache.path())
                .unwrap_err()
                .to_string();
            assert!(error.contains(file), "{error}");
            assert!(
                error.contains("fetch-runtime --target linux-x64"),
                "{error}"
            );
        }
    }

    #[test]
    fn a_cache_file_swapped_after_the_check_does_not_get_into_the_bundle() {
        let cache = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        let payload = sample_payload(cache.path(), Target::LinuxX64);
        fs::write(payload.dir.join("omp-linux-x64"), "omp linux-X64").unwrap();
        let error = payload.add_to(staging.path()).unwrap_err();
        assert!(error.to_string().contains("sha256"), "{error}");
    }

    #[test]
    fn every_target_gets_its_executable_and_every_license_text() {
        for target in Target::ALL {
            let cache = tempfile::tempdir().unwrap();
            let staging = tempfile::tempdir().unwrap();
            let payload = sample_payload(cache.path(), target);
            let files = payload.add_to(staging.path()).unwrap();
            let expected = if target.is_windows() {
                "runtime/omp/omp.exe"
            } else {
                "runtime/omp/omp"
            };
            assert_eq!(files[0].path, expected);
            assert_eq!(files[0].role, FileRole::Agent);
            assert!(files[0].executable);
            assert_eq!(
                fs::read_to_string(staging.path().join(expected)).unwrap(),
                format!("omp {target}")
            );
            let texts: Vec<_> = files[1..].iter().map(|file| file.path.as_str()).collect();
            assert_eq!(
                texts,
                [
                    "licenses/omp/LICENSE",
                    "licenses/omp/THIRD-PARTY-NOTICES.txt",
                    "licenses/omp/BUN-LICENSE.md",
                ]
            );
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = fs::metadata(staging.path().join(expected))
                    .unwrap()
                    .permissions()
                    .mode();
                assert_eq!(mode & 0o777, 0o755);
            }
        }
    }
}
