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
    BundleError, BundleErrorKind, CurrentPointer, FileRole, IntegrityProblem, SignaturePolicy,
    Target, TargetPointer, TrustStore, VerifyScope, layout, read_manifest, resolve_active,
    verify_role,
};
use aidex_drive::{DrivePaths, MANIFEST_FILE_NAME};
use aidex_workspace::display_path;

/// Host-side opt-in to a bundle without a signature, as in the launcher
/// (development only).
const ALLOW_UNSIGNED_ENV: &str = "AIDEX_ALLOW_UNSIGNED";

/// The OMP that came with AiDEX, if it came with one.
pub struct InstalledOmp {
    /// Whose bundle it can be in; the first that has one counts.
    drives: Vec<DrivePaths>,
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
        Self {
            drives: env::current_exe()
                .ok()
                .and_then(|program| drive_of(&program))
                .into_iter()
                .chain(drive.cloned())
                .collect(),
            trust,
            allow_unsigned: env::var(ALLOW_UNSIGNED_ENV).is_ok_and(|value| value == "1"),
            checked: Mutex::new(None),
        }
    }

    /// The version of AiDEX that is installed for this computer, and where.
    fn installed(&self) -> Option<(&DrivePaths, Target, TargetPointer)> {
        let target = Target::host()?;
        self.drives.iter().find_map(|paths| {
            let pointer = CurrentPointer::load(&layout::pointer_path(paths)).ok()??;
            Some((paths, target, pointer.get(target)?.clone()))
        })
    }

    fn verify(&self, paths: &DrivePaths, target: Target) -> Result<CheckedOmp, BundleError> {
        let trust = match &self.trust {
            Some(trust) => trust.clone(),
            None => TrustStore::builtin()?,
        };
        let policy = SignaturePolicy {
            trust: trust.with_drive_revocations(paths)?,
            allow_unsigned: self.allow_unsigned,
        };
        let active = resolve_active(paths, target, VerifyScope::Critical, &policy)?;
        verify_role(&active.bundle, FileRole::Agent)?;
        let omp = active
            .bundle
            .manifest
            .find(&layout::agent_path("omp", target))
            .filter(|file| file.role == FileRole::Agent)
            .ok_or(BundleError::RoleNotIncluded {
                role: FileRole::Agent,
            })?;
        Ok(CheckedOmp {
            program: active.file_path(&omp.path),
            sha256: omp.sha256.clone(),
        })
    }
}

impl BundledOmp for InstalledOmp {
    fn find(&self) -> Option<PathBuf> {
        let (paths, target, entry) = self.installed()?;
        let bundle = layout::versions_dir(paths).join(entry.dir_name().ok()?);
        let omp = layout::agent_path("omp", target);
        // A list that cannot be read is damage, which `check` reports.
        let listed = read_manifest(&bundle).map_or(true, |(manifest, _)| {
            manifest
                .find(&omp)
                .is_some_and(|file| file.role == FileRole::Agent)
        });
        listed.then(|| omp.split('/').fold(bundle, |path, part| path.join(part)))
    }

    fn check(&self) -> Result<CheckedOmp, RuntimeError> {
        // Held while it is checked, so that starts at the same time wait for
        // one check and do not each read the whole program.
        let mut checked = self.checked.lock().unwrap_or_else(PoisonError::into_inner);
        let missing = || {
            refused(&BundleError::RoleNotIncluded {
                role: FileRole::Agent,
            })
        };
        let (paths, target, entry) = self.installed().ok_or_else(missing)?;
        let now = stamp(&self.find().ok_or_else(missing)?);
        if let Some(known) = checked.as_ref()
            && known.manifest_sha256 == entry.manifest_sha256
            && known.stamp.is_some()
            && known.stamp == now
        {
            return Ok(known.omp.clone());
        }
        *checked = None;
        let omp = self.verify(paths, target).map_err(|e| refused(&e))?;
        *checked = Some(Checked {
            omp: omp.clone(),
            manifest_sha256: entry.manifest_sha256,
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
    let paths = DrivePaths::open(root).ok()?;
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
    const REPAIR: &str = "Install AiDEX on this drive again, or go back to the version before it with: aidex update rollback";
    let (code, message) = match e {
        BundleError::Integrity { path, problem, .. } => {
            let what = match problem {
                IntegrityProblem::Missing => "is missing",
                IntegrityProblem::Unlisted => "does not belong to AiDEX",
                _ => "is not the one that came with AiDEX",
            };
            let message = format!("OMP was not started, because the file {path} {what}. {REPAIR}");
            ("integrity_failed", message)
        }
        e => match e.kind() {
            BundleErrorKind::NotInstalled => (
                "runtime_missing",
                "This copy of AiDEX came without OMP".to_owned(),
            ),
            BundleErrorKind::Integrity | BundleErrorKind::Untrusted => (
                "integrity_failed",
                format!(
                    "OMP was not started, because AiDEX cannot tell whether it is genuine: {e}. {REPAIR}"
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

    /// AiDEX can work on another drive than the one it runs from.
    #[test]
    fn the_drive_aidex_runs_from_is_known_by_its_program() {
        let host = tempfile::tempdir().unwrap();
        let options = aidex_drive::InitOptions {
            require_removable: false,
        };
        aidex_drive::init_with(host.path(), options).unwrap();
        let paths = DrivePaths::open(host.path()).unwrap();
        let program = |folder: PathBuf| {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("aidexd"), "").unwrap();
            drive_of(&folder.join("aidexd"))
        };
        let version = layout::versions_dir(&paths).join("0.1.0-a");
        let found = program(version.join("bin")).unwrap();
        assert_eq!(found.root(), paths.root());
        // Something else on a drive is not AiDEX.
        assert!(program(host.path().join("tools")).is_none());
        let elsewhere = tempfile::tempdir().unwrap();
        assert!(program(elsewhere.path().join("bin")).is_none());
    }
}
