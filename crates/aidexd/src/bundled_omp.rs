//! The OMP that came with AiDEX: the `agent` files of the bundle AiDEX runs
//! from, or else of the one installed on the drive it works on.
//!
//! It is large, so the launcher does not hash it on every start of AiDEX.
//! Whoever starts it does that before the first time: the daemon once for as
//! long as it runs, the CLI once for each command. Nothing here keeps a path
//! for later, because the drive can have another letter or mount next time.

use std::{
    env,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::SystemTime,
};

use aidex_adapters::{BundledOmp, CheckedOmp, default_omp};
pub use aidex_adapters::{
    ExecutableSource, OmpCompatibility, RuntimeError, TESTED_OMP, omp_version, test_omp,
};
use aidex_bundle::{
    ActiveBundle, BundleError, BundleErrorKind, CurrentPointer, FileRole, IntegrityProblem,
    SignaturePolicy, Target, TrustStore, VerifyScope, layout, resolve_active, verify_role,
};
use aidex_drive::{DriveLayout, DrivePaths, MANIFEST_FILE_NAME};
use aidex_workspace::display_path;

/// Host-side opt-in to a bundle without a signature, as in the launcher
/// (development only).
const ALLOW_UNSIGNED_ENV: &str = "AIDEX_ALLOW_UNSIGNED";

/// The OMP that came with AiDEX, if it came with one.
pub struct InstalledOmp {
    /// Where AiDEX is installed: the drive it runs from, or else the one it
    /// works on.
    drive: Option<DrivePaths>,
    /// Whether it runs from there. Then it is installed there, whatever the
    /// drive says.
    runs_from_it: bool,
    /// `None` for the keys built into this program.
    trust: Option<TrustStore>,
    allow_unsigned: bool,
    checked: Mutex<Option<Checked>>,
}

/// An OMP that was checked, and what it looked like then.
struct Checked {
    omp: CheckedOmp,
    manifest_sha256: String,
    stamp: Option<Stamp>,
}

/// Where the program is, its length and modification time: one that was
/// replaced since it was checked is checked again.
type Stamp = (PathBuf, u64, Option<SystemTime>);

fn stamp(program: &Path) -> Option<Stamp> {
    let file = std::fs::symlink_metadata(program).ok()?;
    Some((program.to_owned(), file.len(), file.modified().ok()))
}

impl InstalledOmp {
    /// The one for work on `drive`, signed with a key of `trust` (by default
    /// one built into this program).
    pub fn new(drive: Option<&DrivePaths>, trust: Option<TrustStore>) -> Self {
        let own = env::current_exe()
            .ok()
            .and_then(|program| drive_of(&program));
        Self::installed_on(own, drive, trust)
    }

    /// The one for an AiDEX that runs from the drive `own`, if it runs from one.
    fn installed_on(
        own: Option<DrivePaths>,
        drive: Option<&DrivePaths>,
        trust: Option<TrustStore>,
    ) -> Self {
        Self {
            runs_from_it: own.is_some(),
            drive: own.or_else(|| drive.cloned()),
            trust,
            allow_unsigned: env::var(ALLOW_UNSIGNED_ENV).is_ok_and(|value| value == "1"),
            checked: Mutex::new(None),
        }
    }

    /// The bundle AiDEX came in, once its list proved to be the signed one:
    /// no other list can say that there is no OMP. `None` when AiDEX is not
    /// installed on the drive.
    fn bundle(&self, scope: VerifyScope) -> Result<Option<ActiveBundle>, BundleError> {
        let (Some(paths), Some(target)) = (&self.drive, Target::host()) else {
            return Ok(None);
        };
        let trust = match &self.trust {
            Some(trust) => trust.clone(),
            None => TrustStore::builtin()?,
        };
        let policy = SignaturePolicy {
            trust: trust.with_drive_revocations(paths)?,
            allow_unsigned: self.allow_unsigned,
        };
        match resolve_active(paths, target, scope, &policy) {
            Err(BundleError::NotInstalled { .. } | BundleError::TargetNotInstalled { .. })
                if !self.runs_from_it =>
            {
                Ok(None)
            }
            found => found.map(Some),
        }
    }

    /// Where OMP belongs when the list does not say it. Without a version that
    /// is known this names no file.
    fn place(&self) -> Option<PathBuf> {
        let (paths, target) = (self.drive.as_ref()?, Target::host()?);
        let pointer = CurrentPointer::load(&layout::pointer_path(paths));
        let version = pointer.ok().flatten().and_then(|pointer| {
            let entry = pointer.get(target)?;
            entry.dir_name().ok().map(str::to_owned)
        });
        let bundle = layout::versions_dir(paths).join(version.as_deref().unwrap_or("unknown"));
        let omp = layout::agent_path("omp", target);
        Some(omp.split('/').fold(bundle, |path, part| path.join(part)))
    }
}

/// The OMP that `active` lists.
fn listed(active: &ActiveBundle) -> Option<CheckedOmp> {
    let name = layout::agent_path("omp", active.target);
    let file = active.bundle.manifest.find(&name)?;
    (file.role == FileRole::Agent).then(|| CheckedOmp {
        program: active.file_path(&file.path),
        sha256: file.sha256.clone(),
    })
}

impl BundledOmp for InstalledOmp {
    fn find(&self) -> Option<PathBuf> {
        match self.bundle(VerifyScope::Manifest) {
            Ok(active) => active.as_ref().and_then(listed).map(|omp| omp.program),
            // That is damage, which `check` reports, and does not mean that
            // AiDEX came without one.
            Err(_) => self.place(),
        }
    }

    fn check(&self) -> Result<CheckedOmp, RuntimeError> {
        // Held while it is checked, so that starts at the same time wait for
        // one check and do not each read the whole program.
        let mut checked = self.checked.lock().unwrap_or_else(PoisonError::into_inner);
        let omp_in = |scope| {
            let active = self.bundle(scope)?;
            let omp = active.as_ref().and_then(listed);
            active.zip(omp).ok_or(BundleError::RoleNotIncluded {
                role: FileRole::Agent,
            })
        };
        let (active, omp) = omp_in(VerifyScope::Manifest).map_err(|e| refused(&e))?;
        let manifest_sha256 = active.bundle.manifest_sha256;
        let now = stamp(&omp.program);
        if let Some(known) = checked.as_ref()
            && known.manifest_sha256 == manifest_sha256
            && known.stamp.is_some()
            && known.stamp == now
        {
            return Ok(known.omp.clone());
        }
        *checked = None;
        let omp = omp_in(VerifyScope::Critical)
            .and_then(|(active, omp)| verify_role(&active.bundle, FileRole::Agent).map(|_| omp))
            .map_err(|e| refused(&e))?;
        *checked = Some(Checked {
            omp: omp.clone(),
            manifest_sha256,
            stamp: now,
        });
        Ok(omp)
    }
}

/// The drive whose AiDEX `program` is part of.
fn drive_of(program: &Path) -> Option<DrivePaths> {
    let program = std::fs::canonicalize(program).ok()?;
    let root = program
        .ancestors()
        .find(|folder| folder.join(MANIFEST_FILE_NAME).is_file())?;
    // One that cannot be read is still the drive AiDEX runs from.
    let paths = DrivePaths::open(root)
        .unwrap_or_else(|_| DrivePaths::from_layout(root.to_owned(), DriveLayout::default()));
    program
        .starts_with(layout::versions_dir(&paths))
        .then_some(paths)
}

/// The OMP a command starts: the one `AIDEX_OMP` names, else the one that came
/// with AiDEX once it was checked, else the one installed on this computer.
/// `drive` is the drive the command works on.
pub fn omp_for_command(
    drive: Option<&DrivePaths>,
) -> Result<(PathBuf, ExecutableSource), RuntimeError> {
    let bundle = InstalledOmp::new(drive, None);
    match default_omp(|name| env::var_os(name), Some(&bundle)) {
        Some((_, ExecutableSource::Bundle)) => {
            let program = bundle.check()?.program;
            Ok((display_path(&program), ExecutableSource::Bundle))
        }
        Some(found) => Ok(found),
        None => Err(RuntimeError {
            code: "runtime_missing".into(),
            message:
                "this copy of AiDEX came without Oh My Pi, and it is not installed on this computer"
                    .into(),
        }),
    }
}

/// Why OMP is not started, and what to do about it.
fn refused(e: &BundleError) -> RuntimeError {
    let repair = match e {
        // An installation leaves a pointer alone that it cannot read.
        BundleError::Pointer { .. } => {
            "Remove that file, and then install AiDEX on this drive again"
        }
        BundleError::NotInstalled { .. } | BundleError::TargetNotInstalled { .. } => {
            "Install AiDEX on this drive again"
        }
        _ => {
            "Install AiDEX on this drive again, or go back to the version before it with: aidex update rollback"
        }
    };
    let (code, message) = match e {
        BundleError::RoleNotIncluded { .. } => (
            "runtime_missing",
            "This copy of AiDEX came without OMP".to_owned(),
        ),
        BundleError::Integrity { path, problem, .. } => {
            let what = match problem {
                IntegrityProblem::Missing => "is missing",
                IntegrityProblem::Unlisted => "does not belong to AiDEX",
                _ => "is not the one that came with AiDEX",
            };
            let message = format!("OMP was not started, because the file {path} {what}. {repair}");
            ("integrity_failed", message)
        }
        e => match e.kind() {
            BundleErrorKind::NotInstalled
            | BundleErrorKind::Incompatible
            | BundleErrorKind::Integrity
            | BundleErrorKind::Untrusted => (
                "integrity_failed",
                format!(
                    "OMP was not started, because AiDEX cannot tell whether it is genuine: {e}. {repair}"
                ),
            ),
            _ => (
                "launch_failed",
                format!("OMP was not started, because it could not be checked: {e}"),
            ),
        },
    };
    RuntimeError {
        code: code.into(),
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive() -> (tempfile::TempDir, DrivePaths) {
        let host = tempfile::tempdir().unwrap();
        let options = aidex_drive::InitOptions {
            require_removable: false,
        };
        aidex_drive::init_with(host.path(), options).unwrap();
        let paths = DrivePaths::open(host.path()).unwrap();
        (host, paths)
    }

    /// AiDEX can work on another drive than the one it runs from.
    #[test]
    fn the_drive_aidex_runs_from_is_known_by_its_program() {
        let (host, paths) = drive();
        let program = |folder: PathBuf| {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("aidexd"), "").unwrap();
            drive_of(&folder.join("aidexd"))
        };
        let version = layout::versions_dir(&paths).join("0.1.0-a");
        let manifest = host.path().join(MANIFEST_FILE_NAME);
        let kept = std::fs::read(&manifest).unwrap();
        for content in [b"{}".as_slice(), &kept] {
            std::fs::write(&manifest, content).unwrap();
            let found = program(version.join("bin")).unwrap();
            assert_eq!(found.root(), paths.root());
        }
        // Something else on a drive is not AiDEX.
        assert!(program(host.path().join("tools")).is_none());
        let elsewhere = tempfile::tempdir().unwrap();
        assert!(program(elsewhere.path().join("bin")).is_none());
    }

    /// Without a pointer nothing is installed on a drive, unless AiDEX runs
    /// from there: then the pointer was lost, and with it what it came with.
    #[test]
    fn a_lost_pointer_does_not_say_that_aidex_came_without_omp() {
        let (_host, paths) = drive();
        let trust = Some(TrustStore::empty());
        let pointer = layout::pointer_path(&paths);
        for content in [None, Some(r#"{"schema_version":1,"targets":{}}"#)] {
            if let Some(content) = content {
                std::fs::write(&pointer, content).unwrap();
            }
            let elsewhere = InstalledOmp::installed_on(None, Some(&paths), trust.clone());
            assert_eq!(elsewhere.find(), None);
            assert_eq!(elsewhere.check().unwrap_err().code, "runtime_missing");
            let (_other, other) = drive();
            let own = InstalledOmp::installed_on(Some(paths.clone()), Some(&other), trust.clone());
            assert!(own.find().unwrap().starts_with(paths.app()));
            let e = own.check().unwrap_err();
            assert_eq!(e.code, "integrity_failed");
            assert!(
                e.message.ends_with("Install AiDEX on this drive again"),
                "{e}"
            );
        }
    }
}
