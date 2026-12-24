//! `verify_role`: a large optional payload is checked just before it is used instead of
//! on every start.

mod common;

use std::{fs, path::PathBuf};

use aidex_bundle::{
    ActiveBundle, BundleError, BundleErrorKind, FileRole, InstallSource, IntegrityProblem,
    VerifyScope, resolve_active, verify_role,
};
use aidex_drive::DrivePaths;

/// An installed bundle whose agent payload is `runtime/omp/omp` and one data file.
struct Installed {
    drive: tempfile::TempDir,
    omp: PathBuf,
}

impl Installed {
    fn new() -> Self {
        let drive = common::temp_drive();
        let (_source, bundle) = common::bundle(common::host(), "0.1.0", "a");
        common::add_file(
            &bundle,
            "runtime/omp/omp",
            FileRole::Agent,
            b"agent program",
        );
        common::add_file(&bundle, "runtime/omp/data/x", FileRole::Agent, b"data");
        let report = common::install(&InstallSource::Directory(bundle), drive.path()).unwrap();
        let omp = drive
            .path()
            .join("app")
            .join(&report.dir)
            .join("runtime")
            .join("omp")
            .join("omp");
        Self { drive, omp }
    }

    fn start(&self) -> Result<ActiveBundle, BundleError> {
        self.resolve(VerifyScope::Critical)
    }

    fn resolve(&self, scope: VerifyScope) -> Result<ActiveBundle, BundleError> {
        let paths = DrivePaths::open(self.drive.path()).unwrap();
        resolve_active(&paths, common::host(), scope, &common::unsigned())
    }

    fn flip_a_byte(&self) {
        let mut bytes = fs::read(&self.omp).unwrap();
        bytes[3] ^= 1;
        fs::write(&self.omp, bytes).unwrap();
    }
}

#[track_caller]
fn assert_problem(
    result: Result<Vec<PathBuf>, BundleError>,
    path: &str,
    expected: fn(&IntegrityProblem) -> bool,
) {
    match result.unwrap_err() {
        BundleError::Integrity {
            path: found,
            problem,
            ..
        } => {
            assert_eq!(found, path);
            assert!(expected(&problem), "{problem}");
        }
        other => panic!("{other}"),
    }
}

#[test]
fn an_intact_payload_is_returned_ready_to_use() {
    let installed = Installed::new();
    let active = installed.start().unwrap();
    // Four binaries; the payload was not read.
    assert_eq!(active.bundle.verified_files, 4);
    let files = verify_role(&active.bundle, FileRole::Agent).unwrap();
    assert_eq!(files.len(), 2);
    assert!(files.iter().any(|file| {
        file.ends_with("runtime/omp/omp") && fs::read(file).unwrap() == b"agent program"
    }));
}

#[test]
fn a_flipped_byte_stops_the_payload_but_not_aidex_itself() {
    let installed = Installed::new();
    installed.flip_a_byte();
    let active = installed.start().unwrap();
    assert_problem(
        verify_role(&active.bundle, FileRole::Agent),
        "runtime/omp/omp",
        |problem| matches!(problem, IntegrityProblem::DigestMismatch { .. }),
    );
    let error = installed.resolve(VerifyScope::All).unwrap_err();
    assert_eq!(error.kind(), BundleErrorKind::Integrity, "{error}");
}

#[test]
fn a_payload_changed_after_the_start_is_noticed_even_with_a_matching_manifest() {
    let installed = Installed::new();
    let active = installed.start().unwrap();
    verify_role(&active.bundle, FileRole::Agent).unwrap();

    installed.flip_a_byte();
    let dir = &active.bundle.dir;
    let mut manifest = active.bundle.manifest.clone();
    manifest.files.retain(|file| file.path != "runtime/omp/omp");
    common::write_manifest(dir, &manifest);
    let changed = fs::read(&installed.omp).unwrap();
    common::add_file(dir, "runtime/omp/omp", FileRole::Agent, &changed);
    assert_problem(
        verify_role(&active.bundle, FileRole::Agent),
        "runtime/omp/omp",
        |problem| matches!(problem, IntegrityProblem::DigestMismatch { .. }),
    );
}

#[test]
fn nothing_may_be_planted_next_to_the_payload() {
    let installed = Installed::new();
    let active = installed.start().unwrap();
    let beside = installed.omp.parent().unwrap();
    let unlisted = |problem: &IntegrityProblem| *problem == IntegrityProblem::Unlisted;

    let library = beside.join("version.dll");
    fs::write(&library, "planted").unwrap();
    assert_problem(
        verify_role(&active.bundle, FileRole::Agent),
        "runtime/omp/version.dll",
        unlisted,
    );
    fs::remove_file(library).unwrap();

    let nested = beside.join("data").join("y");
    fs::write(&nested, "planted").unwrap();
    assert_problem(
        verify_role(&active.bundle, FileRole::Agent),
        "runtime/omp/data/y",
        unlisted,
    );
    fs::remove_file(nested).unwrap();

    fs::create_dir(beside.join("omp.exe.local")).unwrap();
    assert_problem(
        verify_role(&active.bundle, FileRole::Agent),
        "runtime/omp/omp.exe.local",
        unlisted,
    );
}

#[test]
fn a_bundle_without_the_payload_says_so() {
    let drive = common::temp_drive();
    let (_source, bundle) = common::bundle(common::host(), "0.1.0", "a");
    common::install(&InstallSource::Directory(bundle), drive.path()).unwrap();
    let paths = DrivePaths::open(drive.path()).unwrap();
    let active = resolve_active(
        &paths,
        common::host(),
        VerifyScope::Critical,
        &common::unsigned(),
    )
    .unwrap();
    let error = verify_role(&active.bundle, FileRole::Agent).unwrap_err();
    assert_eq!(error.kind(), BundleErrorKind::NotInstalled);
    assert!(error.to_string().contains("agent"), "{error}");
}

#[cfg(unix)]
#[test]
fn a_linked_payload_is_refused() {
    let installed = Installed::new();
    let active = installed.start().unwrap();
    let moved = installed.drive.path().join("real-omp");
    fs::rename(&installed.omp, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &installed.omp).unwrap();
    assert_problem(
        verify_role(&active.bundle, FileRole::Agent),
        "runtime/omp/omp",
        |problem| *problem == IntegrityProblem::Link,
    );
}
