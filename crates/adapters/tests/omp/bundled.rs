//! The OMP that came with AiDEX. `aidexd` finds and checks it; here a stand-in
//! says what that found, and the program is the peer's Python.
use crate::{Fixture, peer};
use aidex_adapters::*;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
struct Bundle {
    program: PathBuf,
    intact: AtomicBool,
}
impl BundledOmp for Bundle {
    fn find(&self) -> Option<PathBuf> {
        Some(self.program.clone())
    }
    fn check(&self) -> Result<CheckedOmp, RuntimeError> {
        if !self.intact.load(Ordering::SeqCst) {
            return Err(RuntimeError {
                code: "integrity_failed".into(),
                message: "The OMP of AiDEX was changed".into(),
            });
        }
        Ok(CheckedOmp {
            program: self.program.clone(),
            sha256: "0f".repeat(32),
        })
    }
}
/// The peer as the OMP that came with AiDEX.
fn bundled(scenario: &str) -> (Fixture, Arc<Bundle>) {
    let mut omp = peer(scenario);
    let mut config = omp.manager.get("omp").unwrap();
    let bundle = Arc::new(Bundle {
        program: config.executable.into(),
        intact: AtomicBool::new(true),
    });
    omp.manager = omp.manager.with_bundled_omp(bundle.clone());
    // A runtime that names no program gets it.
    config.executable = String::new();
    let saved = omp.manager.save(config).unwrap();
    assert_eq!(saved.executable, "bundle:omp");
    (omp, bundle)
}
#[test]
fn the_omp_of_aidex_runs_turns_and_says_what_it_is() {
    for (scenario, version, compatibility) in [
        ("normal", "18.8.7", OmpCompatibility::Tested),
        // Not the one AiDEX is tested with, and still started.
        ("newer", "19.0.0", OmpCompatibility::Untested),
    ] {
        let (omp, _) = bundled(scenario);
        assert_eq!(omp.turn().unwrap(), "hello world");
        let health = omp.manager.health("omp").unwrap();
        assert_eq!(health.executable_source, Some(ExecutableSource::Bundle));
        assert_eq!(health.version.as_deref(), Some(version));
        assert_eq!(health.compatibility, Some(compatibility));
        assert_eq!(health.tested_version.as_deref(), Some("18.8.7"));
        assert!(health.protocol_ready && health.problem.is_none());
        // Going offline starts nothing, and what is known stays known.
        omp.open.store(false, Ordering::SeqCst);
        let health = omp.manager.health("omp").unwrap();
        assert!(!health.protocol_ready);
        assert_eq!(health.version.as_deref(), Some(version));
    }
}
#[test]
fn a_changed_omp_is_not_started() {
    let (omp, bundle) = bundled("normal");
    let installed = omp.manager.install(Driver::Omp, None).unwrap();
    assert_eq!(installed.executable, "bundle:omp");
    assert_eq!(installed.verified_sha256.len(), 64);
    bundle.intact.store(false, Ordering::SeqCst);
    let e = omp.turn().unwrap_err();
    assert_eq!(e.code, "integrity_failed");
    let health = omp.manager.health("omp").unwrap();
    assert!(health.installed && !health.protocol_ready);
    assert_eq!(health.status, "integrity_failed");
    assert_eq!(health.problem, Some(e.message));
    assert_eq!(health.version, None);
    assert_eq!(
        omp.manager.install(Driver::Omp, None).unwrap_err().code,
        "integrity_failed"
    );
    assert_eq!(
        omp.manager.models("omp").unwrap_err().code,
        "integrity_failed"
    );
    // Nothing of it ran.
    assert!(!omp.workspace.join("omp-launch.json").exists());
    bundle.intact.store(true, Ordering::SeqCst);
    assert_eq!(omp.turn().unwrap(), "hello world");
}
#[test]
fn a_runtime_says_when_aidex_came_without_omp() {
    let omp = peer("normal");
    let mut config = omp.manager.get("omp").unwrap();
    config.executable = "bundle:omp".into();
    omp.manager.save(config.clone()).unwrap();
    assert_eq!(omp.turn().unwrap_err().code, "runtime_missing");
    let health = omp.manager.health("omp").unwrap();
    assert_eq!(health.status, "binary_missing");
    assert!(health.problem.unwrap().contains("came without OMP"));
    // It is a name for OMP only.
    config.driver = Driver::Pi;
    assert_eq!(omp.manager.save(config).unwrap_err().code, "invalid_config");
}
/// A path to a version of AiDEX ends with the update that replaces it, and one
/// with a drive letter on the next computer.
#[test]
fn the_omp_of_aidex_is_stored_by_its_name() {
    let mut omp = peer("normal");
    let of = |version: &str| {
        let versions = omp.drive.canonicalize().unwrap().join("app/versions");
        versions.join(version).join("runtime/omp/omp")
    };
    let (current, former) = (of("0.2.0-b"), of("0.1.0-a"));
    let elsewhere = omp.drive.canonicalize().unwrap().join("tools/omp");
    omp.manager = omp.manager.with_bundled_omp(Arc::new(Bundle {
        program: current.clone(),
        intact: AtomicBool::new(true),
    }));
    let config = omp.manager.get("omp").unwrap();
    for (given, stored) in [
        (current.to_str().unwrap(), "bundle:omp"),
        (former.to_str().unwrap(), "bundle:omp"),
        ("app/versions/0.1.0-a/runtime/omp/omp", "bundle:omp"),
        ("bundle:omp", "bundle:omp"),
        ("omp", "omp"),
        (elsewhere.to_str().unwrap(), "tools/omp"),
    ] {
        let config = RuntimeConfig {
            executable: given.into(),
            ..config.clone()
        };
        assert_eq!(omp.manager.save(config).unwrap().executable, stored);
    }
}
