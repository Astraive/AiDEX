//! The OMP that came with AiDEX: found on a drive wherever it is mounted, and
//! started only while it is the one the signed bundle lists.

mod common;

use std::{
    fs,
    path::{Path, PathBuf},
};

use aidex_adapters::BundledOmp;
use aidex_bundle::{
    BundleFile, BundleManifest, FileRole, InstallSource, KeyPair, KeySource, LAUNCHER_MARKER,
    MANIFEST_FILE_NAME, MANIFEST_SCHEMA_VERSION, PRODUCT_NAME, SIGNATURE_FILE_NAME,
    SignaturePolicy, StatePaths, Target, TrustStore, install_signed, layout, read_manifest,
    read_manifest_bytes, sign_manifest, write_signature,
};
use aidex_drive::DrivePaths;
use aidex_updater::UpdaterConfig;
use aidex_vault::KdfParams;
use aidexd::{Client, ClientError, bundled_omp::InstalledOmp};
use serde_json::{Value, json};

fn host() -> Target {
    Target::host().expect("a named host target")
}

/// A drive in a folder with a space and a letter outside ASCII, and AiDEX on
/// it. `omp` is the program it came with, if it came with one.
struct Installed {
    host: tempfile::TempDir,
    drive: PathBuf,
    key: KeyPair,
}

impl Installed {
    fn new(omp: Option<&[u8]>) -> Self {
        let host = tempfile::tempdir().unwrap();
        let drive = host.path().join("My drive ü");
        fs::create_dir(&drive).unwrap();
        common::init_drive(&drive);
        let this = Self {
            host,
            drive,
            key: KeyPair::generate("omp-tests").unwrap(),
        };
        this.install("0.1.0", omp, Some(&this.key));
        this
    }

    fn trust(&self) -> TrustStore {
        TrustStore::empty().with_key(self.key.trusted_key(KeySource::Explicit))
    }

    fn install(&self, version: &str, omp: Option<&[u8]>, key: Option<&KeyPair>) {
        let source = tempfile::tempdir().unwrap();
        let dir = source.path().join("bundle");
        let mut files = vec![];
        let mut add = |path: String, role, content: &[u8]| {
            let file = dir.join(&path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, content).unwrap();
            files.push(BundleFile::describe(&dir, &path, role, true).unwrap());
        };
        for (role, stem) in [
            (FileRole::Launcher, layout::LAUNCHER_BINARY),
            (FileRole::Cli, layout::CLI_BINARY),
            (FileRole::Daemon, layout::DAEMON_BINARY),
            (FileRole::Helper, layout::HELPER_BINARY),
        ] {
            let content = format!("{stem} {version}\n{LAUNCHER_MARKER}\n");
            add(layout::bin_path(stem, host()), role, content.as_bytes());
        }
        if let Some(omp) = omp {
            add(layout::agent_path("omp", host()), FileRole::Agent, omp);
        }
        let mut manifest = BundleManifest {
            schema_version: MANIFEST_SCHEMA_VERSION,
            product: PRODUCT_NAME.into(),
            version: version.into(),
            git_commit: None,
            source_dirty: None,
            target: host(),
            rust_target: host().default_rust_triple().into(),
            rustc: None,
            created_at: aidex_core::Timestamp::from_unix_millis(1_760_000_000_000).unwrap(),
            min_drive_schema: aidex_drive::CURRENT_SCHEMA_VERSION,
            state: StatePaths::current(),
            files,
            licenses: Vec::new(),
        };
        manifest.normalize();
        fs::write(dir.join(MANIFEST_FILE_NAME), manifest.to_json().unwrap()).unwrap();
        if let Some(key) = key {
            let bytes = read_manifest_bytes(&dir).unwrap();
            write_signature(&dir, &sign_manifest(&bytes, key)).unwrap();
        }
        install_signed(
            &InstallSource::Directory(dir),
            &self.drive,
            &SignaturePolicy::allow_unsigned(self.trust()),
            &mut |_| Ok(()),
        )
        .unwrap();
    }

    /// What one run of the daemon knows.
    fn open(&self) -> InstalledOmp {
        let paths = DrivePaths::open(&self.drive).unwrap();
        InstalledOmp::new(Some(&paths), Some(self.trust()))
    }

    /// The next computer gives the drive another place.
    fn moved(mut self) -> Self {
        let place = self.host.path().join("Another place é");
        fs::rename(&self.drive, &place).unwrap();
        self.drive = place;
        self
    }
}

/// Change one byte and nothing else.
fn flip(program: &Path) {
    let mut bytes = fs::read(program).unwrap();
    bytes[0] ^= 1;
    fs::write(program, bytes).unwrap();
}

#[test]
fn it_is_found_and_checked_wherever_the_drive_is() {
    let mut aidex = Installed::new(Some(b"the program"));
    for _ in 0..2 {
        let omp = aidex.open();
        let checked = omp.check().unwrap();
        assert_eq!(fs::read(&checked.program).unwrap(), b"the program");
        assert_eq!(omp.find(), Some(checked.program.clone()));
        assert!(
            checked
                .program
                .starts_with(fs::canonicalize(&aidex.drive).unwrap())
        );
        aidex = aidex.moved();
    }
}

#[test]
fn a_changed_file_is_refused_and_named() {
    let aidex = Installed::new(Some(b"the program"));
    let name = layout::agent_path("omp", host());
    let omp = aidex.open();
    let program = omp.check().unwrap().program;
    flip(&program);
    for omp in [&omp, &aidex.open()] {
        // It stays the one to use, so nothing else is started for it.
        assert_eq!(omp.find(), Some(program.clone()));
        let e = omp.check().unwrap_err();
        assert_eq!(e.code, "integrity_failed");
        for part in [
            name.as_str(),
            "Install AiDEX on this drive again",
            "aidex update rollback",
        ] {
            assert!(e.message.contains(part), "{e}");
        }
    }
    flip(&program);
    omp.check().unwrap();
    // A library next to it could be loaded by it.
    let library = program.with_file_name("library");
    fs::write(&library, "").unwrap();
    let e = aidex.open().check().unwrap_err();
    assert!(e.message.contains("does not belong to AiDEX"), "{e}");
    fs::remove_file(&library).unwrap();
    // Security software may take the file away.
    fs::remove_file(&program).unwrap();
    assert_eq!(omp.find(), Some(program));
    let e = omp.check().unwrap_err();
    assert_eq!(e.code, "integrity_failed");
    assert!(e.message.contains("is missing"), "{e}");
    // What the message says to do helps.
    aidex.install("0.1.0", Some(b"the program"), Some(&aidex.key));
    omp.check().unwrap();
}

/// The whole program is read, which takes seconds on a slow drive.
#[test]
fn it_is_checked_once_until_it_changes_or_aidex_is_updated() {
    let aidex = Installed::new(Some(b"the program"));
    let omp = aidex.open();
    let program = omp.check().unwrap().program;
    // Only who reads the program sees a change that leaves its time as it was.
    let time = fs::metadata(&program).unwrap().modified().unwrap();
    let touch = || {
        let file = fs::File::options().write(true).open(&program).unwrap();
        file.set_modified(time).unwrap();
    };
    flip(&program);
    touch();
    assert_eq!(omp.check().unwrap().program, program);
    assert_eq!(aidex.open().check().unwrap_err().code, "integrity_failed");
    aidex.install("0.2.0", Some(b"the next program"), Some(&aidex.key));
    let next = omp.check().unwrap().program;
    assert_ne!(next, program);
    assert_eq!(fs::read(next).unwrap(), b"the next program");
}

/// A list without OMP, as one changed by hand.
fn without_omp(bundle: &Path) -> Vec<u8> {
    let (mut manifest, _) = read_manifest(bundle).unwrap();
    manifest.files.retain(|file| file.role != FileRole::Agent);
    manifest.to_json().unwrap()
}

/// Only the signed list says what AiDEX came with. With another one, or none
/// that can be found, it is not known, and that is no reason to look for an
/// OMP elsewhere.
#[test]
fn a_changed_list_does_not_say_that_aidex_came_without() {
    let aidex = Installed::new(Some(b"the program"));
    for damage in ["entry", "list", "pointer", "pin"] {
        let known = aidex.open();
        let program = known.check().unwrap().program;
        let bundle = program.ancestors().nth(3).unwrap();
        let list = bundle.join(MANIFEST_FILE_NAME);
        let pointer = aidex.drive.join("app/current.json");
        match damage {
            "entry" => fs::write(&list, without_omp(bundle)).unwrap(),
            "list" => fs::write(&list, "{}").unwrap(),
            "pointer" => fs::write(&pointer, "{}").unwrap(),
            // The pointer agrees with the changed list, and only the
            // signature does not.
            _ => {
                let changed = without_omp(bundle);
                let (_, pin) = read_manifest(bundle).unwrap();
                let text = fs::read_to_string(&pointer).unwrap();
                let text = text.replace(&pin, &aidex_bundle::sha256_hex(&changed));
                fs::write(&pointer, text).unwrap();
                fs::write(&list, changed).unwrap();
            }
        }
        for omp in [&known, &aidex.open()] {
            let place = omp.find().expect("it is not known that there is none");
            assert_eq!(place == program, damage != "pointer", "{damage}");
            let e = omp.check().unwrap_err();
            assert_eq!(e.code, "integrity_failed", "{damage}: {e}");
            assert!(
                e.message.contains("nstall AiDEX on this drive again"),
                "{damage}: {e}"
            );
        }
        // What the message says to do helps.
        if damage == "pointer" {
            fs::remove_file(&pointer).unwrap();
        }
        aidex.install("0.1.0", Some(b"the program"), Some(&aidex.key));
        known.check().unwrap();
    }
}

#[test]
fn only_a_signed_one_counts_and_aidex_may_come_without() {
    let aidex = Installed::new(None);
    let omp = aidex.open();
    assert_eq!(omp.find(), None);
    assert_eq!(omp.check().unwrap_err().code, "runtime_missing");
    aidex.install("0.3.0", Some(b"the program"), Some(&aidex.key));
    let program = omp.check().unwrap().program;
    // Changed by hand, past what an installation accepts.
    let bundle = program.ancestors().nth(3).unwrap();
    let signature = bundle.join(SIGNATURE_FILE_NAME);
    let stranger = KeyPair::generate("stranger").unwrap();
    for key in [None, Some(&stranger)] {
        fs::remove_file(&signature).unwrap();
        if let Some(key) = key {
            let bytes = read_manifest_bytes(bundle).unwrap();
            write_signature(bundle, &sign_manifest(&bytes, key)).unwrap();
        }
        let e = aidex.open().check().unwrap_err();
        assert_eq!(e.code, "integrity_failed");
        assert!(e.message.contains("genuine"), "{e}");
        let bytes = read_manifest_bytes(bundle).unwrap();
        fs::remove_file(&signature).ok();
        write_signature(bundle, &sign_manifest(&bytes, &aidex.key)).unwrap();
        aidex.open().check().unwrap();
    }
}

/// An OMP that says its version and does nothing else.
const OMP: &str = r#"#!/bin/sh
[ "$1" = --version ] && { echo omp/18.8.7; exit; }
exit 1
"#;

#[test]
fn the_daemon_uses_it_and_reports_it() {
    uses_and_reports(OMP.as_bytes());
}

/// Run by hand with the executable of a release:
/// `AIDEX_TEST_OMP=/path/to/omp cargo test -p aidexd --test bundled_omp -- --ignored`.
#[test]
#[ignore = "needs AIDEX_TEST_OMP, the executable of OMP 18.8.7"]
fn the_daemon_uses_the_real_one_and_reports_it() {
    let omp = std::env::var_os("AIDEX_TEST_OMP").expect("set AIDEX_TEST_OMP");
    uses_and_reports(&fs::read(omp).unwrap());
}

fn uses_and_reports(omp: &[u8]) {
    let aidex = Installed::new(Some(omp));
    let mut options = common::options();
    options.updater = Some(UpdaterConfig::new(aidex.trust()));
    let _daemon = common::start(&aidex.drive, options, |daemon| {
        // Tiny Argon2id cost keeps debug-build tests fast; production uses the default.
        daemon
            .services()
            .vault()
            .set_kdf_params(KdfParams::new(8, 1, 1).unwrap());
    });
    let mut client = Client::connect(&aidex.drive, "test-bundled-omp").unwrap();
    client
        .call(
            "vault.init",
            json!({"passphrase": "fixture passphrase only"}),
        )
        .unwrap();
    // Nobody has to know where it is, and no path is kept.
    let runtime = client
        .call("runtime.add", json!({"id": "omp", "driver": "omp"}))
        .unwrap();
    assert_eq!(runtime["executable"], "bundle:omp");
    let found = client
        .call("runtime.install", json!({"driver": "omp"}))
        .unwrap();
    assert_eq!(found["executable"], "bundle:omp");
    let program = aidex.open().check().unwrap().program;
    assert_eq!(found["verified_sha256"], aidex_bundle::sha256_hex(omp));
    let health = client.call("runtime.health", json!({"id": "omp"})).unwrap();
    assert_eq!(health["executable_source"], "bundle");
    assert_eq!(health["tested_version"], "18.8.7");
    assert_eq!(health["problem"], Value::Null);
    if cfg!(unix) {
        assert_eq!(health["version"], "18.8.7");
        assert_eq!(health["compatibility"], "tested");
    }

    flip(&program);
    let health = client.call("runtime.health", json!({"id": "omp"})).unwrap();
    assert_eq!(health["status"], "integrity_failed");
    assert_eq!(health["protocol_ready"], false);
    assert_eq!(health["version"], Value::Null);
    let problem = health["problem"].as_str().unwrap();
    assert!(problem.contains("is not the one that came with AiDEX"));
    for (method, params) in [
        ("runtime.models", json!({"id": "omp"})),
        ("runtime.install", json!({"driver": "omp"})),
    ] {
        let Err(ClientError::Rpc { message, data, .. }) = client.call(method, params) else {
            panic!("{method} was not refused");
        };
        assert_eq!(data.unwrap()["reason"], "integrity_failed");
        assert_eq!(message, problem);
    }
    // A list that says there is no OMP counts as little as the program did,
    // also for a runtime that would take one of this computer.
    flip(&program);
    let bundle = program.ancestors().nth(3).unwrap();
    fs::write(bundle.join(MANIFEST_FILE_NAME), without_omp(bundle)).unwrap();
    client
        .call(
            "runtime.add",
            json!({"id": "any", "driver": "omp", "executable": "omp"}),
        )
        .unwrap();
    for id in ["omp", "any"] {
        let health = client.call("runtime.health", json!({"id": id})).unwrap();
        assert_eq!(health["status"], "integrity_failed");
        assert_eq!(health["executable_source"], "bundle");
        let problem = health["problem"].as_str().unwrap();
        assert!(problem.contains("bundle.json is not the one that came with AiDEX"));
        let Err(ClientError::Rpc { data, .. }) = client.call("runtime.models", json!({"id": id}))
        else {
            panic!("runtime.models was not refused");
        };
        assert_eq!(data.unwrap()["reason"], "integrity_failed");
    }
}
