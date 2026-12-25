//! `aidex agent` and `aidex doctor` with the OMP that came with AiDEX, on a
//! computer that has nothing AiDEX could use.

// The OMP is a shell script here, or the real one for Linux and macOS.
#![cfg(unix)]

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use aidex_bundle::{
    BundleFile, BundleManifest, FileRole, InstallSource, KeyPair, KeySource, LAUNCHER_MARKER,
    MANIFEST_FILE_NAME, MANIFEST_SCHEMA_VERSION, PRODUCT_NAME, SignaturePolicy, StatePaths, Target,
    TrustStore, install_signed, layout, read_manifest_bytes, sign_manifest, write_signature,
};
use serde_json::Value;

/// Says its version and answers what AiDEX asks at the start, with what a shell
/// has built in: there is no `PATH`.
const SCRIPT: &str = r#"#!/bin/sh
[ -z "$PATH" ] || exit 3
[ "$1" = --version ] && { echo omp/VERSION; exit; }
echo '{"type":"ready","protocolVersion":1}'
while read -r line; do case $line in
*'"negotiate_protocol"'*) echo '{"type":"response","id":"protocol","success":true}' ;;
*'"get_state"'*) echo '{"type":"response","id":"state","success":true}' ;;
esac; done
"#;

struct Drive {
    host: tempfile::TempDir,
    root: PathBuf,
    key: KeyPair,
}

impl Drive {
    /// A drive in a folder with a space and a letter outside ASCII.
    fn new() -> Self {
        let host = tempfile::tempdir().unwrap();
        let root = host.path().join("My drive ü");
        Self::init(&root);
        let key = KeyPair::generate("cli-tests").unwrap();
        Self { host, root, key }
    }

    fn init(root: &Path) {
        fs::create_dir(root).unwrap();
        let options = aidex_drive::InitOptions {
            require_removable: false,
        };
        aidex_drive::init_with(root, options).unwrap();
    }

    /// Install an AiDEX that comes with `omp`, or without one.
    fn install<'a>(&self, version: &str, omp: impl Into<Option<&'a [u8]>>) {
        let target = Target::host().unwrap();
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
            add(layout::bin_path(stem, target), role, content.as_bytes());
        }
        if let Some(omp) = omp.into() {
            add(layout::agent_path("omp", target), FileRole::Agent, omp);
        }
        let mut manifest = BundleManifest {
            schema_version: MANIFEST_SCHEMA_VERSION,
            product: PRODUCT_NAME.into(),
            version: version.into(),
            git_commit: None,
            source_dirty: None,
            target,
            rust_target: target.default_rust_triple().into(),
            rustc: None,
            created_at: aidex_core::Timestamp::from_unix_millis(1_760_000_000_000).unwrap(),
            min_drive_schema: aidex_drive::CURRENT_SCHEMA_VERSION,
            state: StatePaths::current(),
            files,
            licenses: Vec::new(),
        };
        manifest.normalize();
        fs::write(dir.join(MANIFEST_FILE_NAME), manifest.to_json().unwrap()).unwrap();
        let bytes = read_manifest_bytes(&dir).unwrap();
        write_signature(&dir, &sign_manifest(&bytes, &self.key)).unwrap();
        let trust = TrustStore::empty().with_key(self.key.trusted_key(KeySource::Explicit));
        install_signed(
            &InstallSource::Directory(dir),
            &self.root,
            &SignaturePolicy::require(trust),
            &mut |_| Ok(()),
        )
        .unwrap();
    }

    /// Run `aidex --json <args>` the way the launcher does, with a `PATH` and a
    /// home that hold nothing.
    fn aidex(&self, args: &[&str]) -> Output {
        self.aidex_with(args, &[])
    }

    /// The same with some variables of its own.
    fn aidex_with(&self, args: &[&str], variables: &[(&str, &Path)]) -> Output {
        let home = self.host.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_aidex"))
            .arg("--json")
            .args(args)
            .env_clear()
            .env("PATH", "")
            .env("HOME", &home)
            .env("TMPDIR", self.host.path())
            .env("AIDEX_DRIVE_ROOT", &self.root)
            .env(
                "AIDEX_DEV_TRUSTED_KEYS",
                format!("cli-tests={}", self.key.public_key_hex()),
            )
            .envs(variables.iter().copied())
            .current_dir(self.host.path())
            .output()
            .unwrap();
        // It leaves nothing on the computer.
        assert_eq!(fs::read_dir(&home).unwrap().count(), 0);
        output
    }

    /// The only version of AiDEX on it.
    fn bundle(&self) -> PathBuf {
        let versions = self.root.join("app/versions");
        let version = fs::read_dir(versions).unwrap().next().unwrap().unwrap();
        version.path()
    }

    fn omp(&self) -> PathBuf {
        self.bundle().join("runtime/omp/omp")
    }

    /// Put an executable `script` in the folder with the drive.
    fn program(&self, path: &str, script: &str) -> PathBuf {
        let program = self.host.path().join(path);
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        program
    }
}

#[track_caller]
fn report(output: &Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    json(output)
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap()
}

/// `omp` starts wherever the drive is, and no more once it was changed.
fn starts_wherever_the_drive_is(omp: &[u8]) {
    let mut drive = Drive::new();
    drive.install("0.1.0", omp);
    for place in ["Another place é", "Moved again ñ"] {
        let test = report(&drive.aidex(&["agent", "test"]));
        let list = report(&drive.aidex(&["agent", "list"]));
        // It also says that this folder is not a removable drive.
        let doctor = json(&drive.aidex(&["doctor"]));
        for omp in [&test, &list["agents"][0], &doctor["oh_my_pi"]] {
            assert_eq!(omp["available"], true);
            assert_eq!(omp["source"], "bundle");
            assert_eq!(omp["version"], "18.8.7");
            assert_eq!(omp["compatibility"], "tested");
            assert_eq!(omp["tested_version"], "18.8.7");
        }
        let place = drive.host.path().join(place);
        fs::rename(&drive.root, &place).unwrap();
        drive.root = place;
    }

    let program = drive.omp();
    let mut bytes = fs::read(&program).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&program, bytes).unwrap();
    for command in [["agent", "test"].as_slice(), &["chat"]] {
        let refused = drive.aidex(command);
        assert_eq!(refused.status.code(), Some(11), "{refused:?}");
        let said = String::from_utf8_lossy(&refused.stderr).into_owned();
        assert!(said.contains("runtime/omp/omp is not the one that came with AiDEX"));
        assert!(said.contains("Install AiDEX on this drive again"));
    }
    let list = report(&drive.aidex(&["agent", "list"]));
    assert_eq!(list["agents"][0]["available"], false);
    assert_eq!(list["agents"][0]["damaged"], true);
    let doctor = json(&drive.aidex(&["doctor"]));
    assert_eq!(doctor["oh_my_pi"]["damaged"], true);
}

/// One test, because a program that another test still writes cannot start.
#[test]
fn the_omp_that_came_with_aidex_is_used_and_reported() {
    starts_wherever_the_drive_is(SCRIPT.replace("VERSION", "18.8.7").as_bytes());

    let drive = Drive::new();
    drive.install("0.1.0", SCRIPT.replace("VERSION", "19.0.0").as_bytes());
    let omp = report(&drive.aidex(&["agent", "test"]));
    assert_eq!(omp["version"], "19.0.0");
    assert_eq!(omp["compatibility"], "untested");

    // One that says its version but does not run.
    let broken = "#!/bin/sh\n[ \"$1\" = --version ] && { echo 18.8.7; exit; }\necho 'no library' >&2; exit 4\n";
    let drive = Drive::new();
    drive.install("0.1.0", broken.as_bytes());
    let failed = drive.aidex(&["agent", "test"]);
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    assert!(String::from_utf8_lossy(&failed.stderr).contains("no library"));

    another_omp_is_used_only_when_aidex_came_without();
    a_named_omp_is_relative_to_where_the_command_runs();
}

/// The one on `PATH` is used when the signed list says that AiDEX came without
/// one, and not when the list was changed or cannot be found.
fn another_omp_is_used_only_when_aidex_came_without() {
    let drive = Drive::new();
    let other = "#!/bin/sh\necho ran >> \"${0%/*}/ran\"\necho omp/18.8.7\n";
    let on_path = drive.program("computer/omp", other);
    let folder = on_path.parent().unwrap();
    let ran = || fs::remove_file(folder.join("ran")).is_ok();
    let path = [("PATH", folder)];

    drive.install("0.1.0", None);
    let list = report(&drive.aidex_with(&["agent", "list"], &path));
    assert_eq!(list["agents"][0]["source"], "path");
    assert!(ran());
    // What someone put among the programs of AiDEX is not the one of this
    // computer, although the launcher has them first in `PATH`.
    let bundle = drive.bundle();
    let planted = bundle.join("bin/omp");
    fs::copy(&on_path, &planted).unwrap();
    let started = [
        ("PATH", planted.parent().unwrap()),
        ("AIDEX_BUNDLE_DIR", &bundle),
    ];
    let list = report(&drive.aidex_with(&["agent", "list"], &started));
    assert_eq!(list["agents"][0]["available"], false);
    assert_eq!(list["agents"][0]["source"], Value::Null);
    assert!(!planted.with_file_name("ran").exists());

    let drive = Drive {
        host: drive.host,
        root: drive.root.with_file_name("Second drive"),
        key: drive.key,
    };
    Drive::init(&drive.root);
    drive.install("0.1.0", SCRIPT.replace("VERSION", "18.8.7").as_bytes());
    let bundle = drive.bundle();
    for damaged in [
        bundle.join(MANIFEST_FILE_NAME),
        drive.root.join("app/current.json"),
    ] {
        let kept = fs::read(&damaged).unwrap();
        fs::write(&damaged, "{}").unwrap();
        for command in [["agent", "test"].as_slice(), &["chat", "hello"]] {
            let refused = drive.aidex_with(command, &path);
            assert_eq!(refused.status.code(), Some(11), "{refused:?}");
            let said = String::from_utf8_lossy(&refused.stderr).into_owned();
            assert!(said.contains("nstall AiDEX on this drive again"), "{said}");
        }
        let list = report(&drive.aidex_with(&["agent", "list"], &path));
        assert_eq!(list["agents"][0]["source"], "bundle");
        assert_eq!(list["agents"][0]["damaged"], true);
        assert!(!ran(), "the OMP of this computer was started");
        fs::write(&damaged, kept).unwrap();
        report(&drive.aidex(&["agent", "test"]));
    }
}

/// OMP is started in another folder than the command.
fn a_named_omp_is_relative_to_where_the_command_runs() {
    let drive = Drive::new();
    drive.program("tools/omp", &SCRIPT.replace("VERSION", "18.8.7"));
    let named = [("AIDEX_OMP", Path::new("./tools/omp"))];
    let omp = report(&drive.aidex_with(&["agent", "test"], &named));
    assert_eq!(omp["source"], "override");
    assert_eq!(omp["version"], "18.8.7");
    let chat = drive.aidex_with(&["chat", "hello"], &named);
    assert!(chat.status.success(), "{chat:?}");
}

/// Run by hand with the executable of a release:
/// `AIDEX_TEST_OMP=/path/to/omp cargo test -p aidex-cli --test agent -- --ignored`.
#[test]
#[ignore = "needs AIDEX_TEST_OMP, the executable of OMP 18.8.7"]
fn the_real_omp_starts_from_the_bundle() {
    let omp = std::env::var_os("AIDEX_TEST_OMP").expect("set AIDEX_TEST_OMP");
    starts_wherever_the_drive_is(&fs::read(Path::new(&omp)).unwrap());
}
