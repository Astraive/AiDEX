//! Synthetic packages for tests. Every key is generated at run time and stored nowhere.

use crate::{
    install::Setup,
    target::{self, Target},
};
use aidex_bundle::{
    archive::{archive_file_name, bundle_root_name, write_archive, ArchiveFormat},
    layout, read_manifest_bytes, sign_manifest, verify_bundle, write_signature, BundleFile,
    BundleManifest, FileRole, KeyPair, KeySource, LicenseEntry, StatePaths, Target as Host,
    TrustStore, VerifyScope, LAUNCHER_MARKER, MANIFEST_FILE_NAME, MANIFEST_SCHEMA_VERSION,
    PRODUCT_NAME,
};
use aidex_core::Timestamp;
use aidex_updater::{SelfTestFn, SelfTestReport, UpdaterConfig};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

/// How a package is built. Its programs are texts, except a launcher that a test gives.
#[derive(Clone)]
pub struct Bundle {
    version: String,
    target: Host,
    signed: bool,
    launcher: Option<String>,
    license: String,
    large_bytes: usize,
    claimed_bytes: u64,
}

impl Bundle {
    pub fn new(version: &str) -> Self {
        Self {
            version: version.into(),
            target: Host::host().expect("tests run on a named computer"),
            signed: true,
            launcher: None,
            license: "MIT License\n".into(),
            large_bytes: 0,
            claimed_bytes: 0,
        }
    }

    pub fn unsigned(mut self) -> Self {
        self.signed = false;
        self
    }

    pub fn target(mut self, target: Host) -> Self {
        self.target = target;
        self
    }

    /// A shell script that runs when AiDEX is opened.
    #[cfg(unix)]
    pub fn launcher(mut self, script: &str) -> Self {
        self.launcher = Some(script.into());
        self
    }

    /// Another build of the same version.
    pub fn rebuilt(mut self) -> Self {
        self.license.push_str("Built again\n");
        self
    }

    /// Add a file of this size.
    #[cfg(target_os = "linux")]
    pub fn large(mut self, bytes: usize) -> Self {
        self.large_bytes = bytes;
        self
    }

    /// Let `bundle.json` list a file of this size, which is not there.
    pub fn claiming(mut self, bytes: u64) -> Self {
        self.claimed_bytes = bytes;
        self
    }

    fn write(&self, dir: &Path) {
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::create_dir_all(dir.join("licenses/aidex")).unwrap();
        let mut files = Vec::new();
        for (role, stem) in [
            (FileRole::Launcher, layout::LAUNCHER_BINARY),
            (FileRole::Cli, layout::CLI_BINARY),
            (FileRole::Daemon, layout::DAEMON_BINARY),
            (FileRole::Helper, layout::HELPER_BINARY),
        ] {
            let path = layout::bin_path(stem, self.target);
            let text = match (role, &self.launcher) {
                (FileRole::Launcher, Some(script)) => {
                    format!("#!/bin/sh\n# {LAUNCHER_MARKER}\n{script}\n")
                }
                (FileRole::Launcher, None) => format!("{LAUNCHER_MARKER} {}", self.version),
                _ => format!("{stem} {}", self.version),
            };
            fs::write(dir.join(&path), text).unwrap();
            files.push(BundleFile::describe(dir, &path, role, true).unwrap());
        }
        let license = "licenses/aidex/LICENSE";
        fs::write(dir.join(license), &self.license).unwrap();
        files.push(BundleFile::describe(dir, license, FileRole::Doc, false).unwrap());
        if self.large_bytes > 0 {
            let large = "licenses/aidex/LARGE";
            fs::write(dir.join(large), vec![b'x'; self.large_bytes]).unwrap();
            files.push(BundleFile::describe(dir, large, FileRole::Doc, false).unwrap());
        }
        if self.claimed_bytes > 0 {
            files.push(BundleFile {
                path: "docs/large.txt".into(),
                size: self.claimed_bytes,
                ..files.last().unwrap().clone()
            });
        }
        let mut manifest = BundleManifest {
            schema_version: MANIFEST_SCHEMA_VERSION,
            product: PRODUCT_NAME.into(),
            version: self.version.clone(),
            git_commit: None,
            source_dirty: None,
            target: self.target,
            rust_target: self.target.default_rust_triple().into(),
            rustc: None,
            created_at: Timestamp::from_unix_millis(1_760_000_000_000).unwrap(),
            min_drive_schema: aidex_drive::CURRENT_SCHEMA_VERSION,
            state: StatePaths::current(),
            files,
            licenses: vec![LicenseEntry {
                component: "aidex-cli".into(),
                version: self.version.clone(),
                spdx: "MIT".into(),
                source: "workspace".into(),
                path: Some(license.into()),
            }],
        };
        manifest.normalize();
        fs::write(dir.join(MANIFEST_FILE_NAME), manifest.to_json().unwrap()).unwrap();
    }
}

/// A signing key, and folders that are deleted at the end.
pub struct Fixture {
    pub key: KeyPair,
    root: tempfile::TempDir,
}

impl Fixture {
    pub fn new() -> Self {
        Self {
            key: KeyPair::generate("setup-tests").unwrap(),
            root: tempfile::tempdir().unwrap(),
        }
    }

    /// Trust [`key`](Self::key), and call every new version runnable: the programs are texts.
    pub fn config(&self) -> UpdaterConfig {
        self.config_that(|| ())
    }

    /// The same, but call `test` where the programs of a new version are tried.
    pub fn config_that(&self, test: impl Fn() + Send + Sync + 'static) -> UpdaterConfig {
        let trust = TrustStore::empty().with_key(self.key.trusted_key(KeySource::Explicit));
        let self_test = SelfTestFn(move |_: &Path, _: &BundleManifest, _: &Path| {
            test();
            Ok(SelfTestReport::default())
        });
        UpdaterConfig::new(trust).with_self_test(Arc::new(self_test))
    }

    /// Setup for a user whose application data is in [`local_data`](Self::local_data).
    pub fn setup(&self) -> Setup {
        Setup::new(self.config(), Some(self.local_data()))
    }

    pub fn local_data(&self) -> PathBuf {
        self.root.path().join("local-data")
    }

    /// Where a standard install goes.
    pub fn standard_root(&self) -> PathBuf {
        PathBuf::from(
            target::inspect(&Target::Standard, Some(&self.local_data()))
                .unwrap()
                .root,
        )
    }

    /// The folder `name`, created if need be.
    pub fn folder(&self, name: &str) -> PathBuf {
        let folder = self.root.path().join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// An unpacked package in the folder `name`.
    pub fn bundle(&self, name: &str, bundle: &Bundle) -> PathBuf {
        let dir = self
            .folder(name)
            .join(bundle_root_name(&bundle.version, bundle.target));
        bundle.write(&dir);
        if bundle.signed {
            let manifest = read_manifest_bytes(&dir).unwrap();
            write_signature(&dir, &sign_manifest(&manifest, &self.key)).unwrap();
        }
        dir
    }

    /// A package file in the folder `name`.
    pub fn archive(&self, name: &str, bundle: &Bundle) -> PathBuf {
        let unpacked = self.bundle(&format!("{name}-unpacked"), bundle);
        let file = self
            .folder(name)
            .join(archive_file_name(&bundle.version, bundle.target));
        let verified = verify_bundle(&unpacked, VerifyScope::All).unwrap();
        write_archive(&verified, &file, ArchiveFormat::for_target(bundle.target)).unwrap();
        file
    }
}
