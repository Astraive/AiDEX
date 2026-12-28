//! Install jobs: an install that runs in the background, for setup programs.
//!
//! A job is [`Updater::apply_monitored`] with the strictest options: the package must be
//! signed by a key this build trusts, and neither an unsigned nor an older one is ever
//! accepted. A build that trusts no key installs nothing: its jobs fail, and all that they
//! change on the drive are the receipts. Before the install, the job finishes or undoes
//! what an interrupted one left, so starting again is the way to continue; only a program
//! that does not know the signer of the interrupted version leaves it as it is and says so.
//! Afterwards the job checks that the launcher would start the version it installed.
//!
//! A job that was cancelled in time ends as cancelled, whatever else ended it: also if
//! another program has the drive, if the drive is gone, or if it was still at what an
//! interrupted install left. That is then left for the next job.
//!
//! Every job leaves a receipt in the drive's `.aidex/runtime/install-jobs/`, without any
//! path of the computer, also one that fails before it has changed anything else. Receipts
//! are a history, not a journal: a drive that is full or gone does not get one, nothing is
//! ever recovered from them, and only the newest [`KEEP_RECEIPTS`] stay.

use std::{
    collections::HashMap,
    fmt, fs,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use aidex_bundle::{
    BundleError, SignatureError, VerifyScope, ensure_drive_dir, required_free_bytes,
    resolve_active, steps, write_atomic,
};
use aidex_core::{EntityId, Timestamp};
use aidex_drive::{DriveError, DrivePaths};
use serde::{Deserialize, Serialize};

use crate::{
    ApplyOptions, ApplyReport, CancelToken, Checkpoint, Interrupted, Monitor, Phase, Progress,
    UpdateAction, UpdateError, UpdateSource, Updater, UpdaterConfig, drive::Presence,
};

const RECEIPTS_DIR: &str = "install-jobs";
/// Receipts a drive keeps; the end of a job removes the oldest ones beyond that.
pub const KEEP_RECEIPTS: usize = 20;
const RECEIPT_SCHEMA_VERSION: u32 = 1;
/// Largest receipt that is read back.
const MAX_RECEIPT_BYTES: u64 = 64 * 1024;

/// Where a job is.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Running,
    /// The new version is active, or the same one was already.
    Completed,
    /// It stopped with an error. The version that was active before still is, unless the
    /// error says otherwise.
    Failed,
    /// It was cancelled before the new version was activated.
    Cancelled,
    /// Its program ended first. The next job or start of AiDEX puts the drive in order.
    Interrupted,
}

/// Why a job failed, for a person who has to do something about it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobErrorCode {
    /// The drive has not enough free space.
    LowSpace,
    /// The drive cannot be written.
    ReadOnly,
    /// The drive was unplugged.
    DriveRemoved,
    /// Another install, update, or rollback is running on the drive.
    Busy,
    /// The package has no signature.
    NotSigned,
    /// The package is signed by a key this build does not trust (any more), or this build
    /// trusts none.
    UntrustedKey,
    /// The package, or its signature, is not what was published.
    Damaged,
    /// The package is for another kind of computer or a newer drive format.
    Incompatible,
    /// The drive already has a newer version, or another build of this one.
    NotNewer,
    /// There is no package at the place that was given.
    NoPackage,
    /// The new version does not run on this computer.
    SelfTestFailed,
    /// A file that is not from AiDEX has the name of a launcher.
    Occupied,
    /// Anything else.
    Failed,
}

impl JobErrorCode {
    /// A sentence for the person who started the job.
    pub fn message(self) -> &'static str {
        match self {
            Self::LowSpace => "The drive does not have enough free space.",
            Self::ReadOnly => "AiDEX cannot write to this drive.",
            Self::DriveRemoved => "The drive was removed. Connect it and try again.",
            Self::Busy => "Another install or update is running on this drive.",
            Self::NotSigned => "This package is not signed, so AiDEX does not install it.",
            Self::UntrustedKey => "This version of AiDEX does not trust the signer of the package.",
            Self::Damaged => "The package is damaged. Download it again.",
            Self::Incompatible => "This package does not fit this computer or this drive.",
            Self::NotNewer => "The drive already has this version or a newer one.",
            Self::NoPackage => "There is no AiDEX package to install.",
            Self::SelfTestFailed => "The new version does not run on this computer.",
            Self::Occupied => {
                "A file on the drive has the name of the AiDEX launcher. Move it and try again."
            }
            Self::Failed => "The installation failed.",
        }
    }
}

/// Why a job, or an attempt to start one, failed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct JobError {
    pub code: JobErrorCode,
    /// The finer, stable reason ([`UpdateError::reason`]).
    pub reason: String,
    /// [`JobErrorCode::message`], or a more exact sentence.
    pub message: String,
    /// What exactly went wrong, for a report. It can name folders of the computer, so
    /// receipts do not have it.
    pub detail: Option<String>,
    /// The free space the install needs, and what the drive has ([`JobErrorCode::LowSpace`]).
    pub required_bytes: Option<u64>,
    pub available_bytes: Option<u64>,
}

impl fmt::Display for JobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for JobError {}

impl From<&UpdateError> for JobError {
    fn from(error: &UpdateError) -> Self {
        let code = code(error);
        let message = match error {
            UpdateError::NoTrustedKey => {
                "This build of AiDEX has no release key, so it cannot install anything."
            }
            UpdateError::RecoveryUntrusted { .. } => {
                "An earlier installation on this drive did not finish, and this version of AiDEX does not know its signer. Run the setup that started it again."
            }
            UpdateError::NotNewer { .. } => {
                "Another build of this version is installed already. It is not damaged, so nothing was replaced."
            }
            UpdateError::LauncherMissing => {
                "The new version is installed, but its launcher could not be written. Try again."
            }
            _ => code.message(),
        };
        let (required_bytes, available_bytes) = match error {
            UpdateError::LowSpace {
                available,
                required,
            } => (Some(*required), Some(*available)),
            _ => (None, None),
        };
        Self {
            code,
            reason: error.reason().to_owned(),
            message: message.to_owned(),
            detail: Some(error.to_string()),
            required_bytes,
            available_bytes,
        }
    }
}

fn code(error: &UpdateError) -> JobErrorCode {
    match error {
        UpdateError::LowSpace { .. } => JobErrorCode::LowSpace,
        UpdateError::ReadOnly => JobErrorCode::ReadOnly,
        UpdateError::DriveRemoved => JobErrorCode::DriveRemoved,
        UpdateError::Busy { .. } => JobErrorCode::Busy,
        UpdateError::Signature(SignatureError::Unsigned) => JobErrorCode::NotSigned,
        UpdateError::NoTrustedKey
        | UpdateError::RecoveryUntrusted { .. }
        | UpdateError::Signature(
            SignatureError::UnknownKey { .. }
            | SignatureError::RevokedKey { .. }
            | SignatureError::KeyNotValid { .. },
        ) => JobErrorCode::UntrustedKey,
        UpdateError::Signature(
            SignatureError::Malformed(_)
            | SignatureError::ManifestMismatch { .. }
            | SignatureError::BadSignature { .. },
        )
        | UpdateError::ChecksumMismatch { .. }
        | UpdateError::ChecksumMissing { .. }
        | UpdateError::Tampered { .. }
        | UpdateError::MissingCriticalFile { .. }
        | UpdateError::UnsafeArchive { .. }
        | UpdateError::ArchiveTooLarge { .. }
        | UpdateError::InvalidVersion { .. }
        | UpdateError::Bundle(
            BundleError::Manifest { .. } | BundleError::Archive(_) | BundleError::InvalidSource(_),
        ) => JobErrorCode::Damaged,
        UpdateError::UnsupportedHost
        | UpdateError::WrongTarget { .. }
        | UpdateError::IncompatibleDriveSchema { .. }
        | UpdateError::HostExtraction => JobErrorCode::Incompatible,
        UpdateError::NotNewer { .. }
        | UpdateError::Downgrade { .. }
        | UpdateError::DowngradeNotPrevious { .. } => JobErrorCode::NotNewer,
        UpdateError::SourceNotFound { .. }
        | UpdateError::InvalidSource(_)
        | UpdateError::NoPackage { .. } => JobErrorCode::NoPackage,
        UpdateError::SelfTestFailed { .. } => JobErrorCode::SelfTestFailed,
        UpdateError::Bundle(BundleError::Occupied { .. }) => JobErrorCode::Occupied,
        UpdateError::RecoveryRequired { .. }
        | UpdateError::NotInstalled { .. }
        | UpdateError::NoPrevious { .. }
        | UpdateError::LauncherMissing
        | UpdateError::Cancelled
        | UpdateError::Interrupted(_)
        | UpdateError::Bundle(_)
        | UpdateError::Io { .. } => JobErrorCode::Failed,
    }
}

/// What a completed job installed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Installed {
    /// [`UpdateAction::UpToDate`] if this very version was already active and intact.
    pub action: UpdateAction,
    pub version: String,
    /// Its folder below the drive's `app/`.
    pub dir: String,
    /// The version that was active before and stays on the drive for a rollback.
    pub previous: Option<String>,
    /// What did not work, though the version runs. Not in receipts, as it can name folders
    /// of the computer.
    pub warnings: Vec<String>,
}

impl From<&ApplyReport> for Installed {
    fn from(report: &ApplyReport) -> Self {
        let previous = match report.action {
            // A damaged copy is no way back.
            UpdateAction::Repair | UpdateAction::UpToDate => None,
            _ => report.from.as_ref(),
        };
        Self {
            action: report.action,
            version: report.to.version.clone(),
            dir: report.to.dir.clone(),
            previous: previous.map(|from| from.version.clone()),
            warnings: report.warnings.clone(),
        }
    }
}

/// A snapshot of a job.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InstallJob {
    pub id: String,
    pub drive_root: PathBuf,
    pub started_at: Timestamp,
    pub state: JobState,
    /// What it is, or was last, doing.
    pub phase: Phase,
    /// Bytes read and written so far, over all phases; never goes back.
    pub bytes_done: u64,
    /// All bytes it will read and write; 0 while that is not known.
    pub bytes_total: u64,
    /// The version that is installed was found damaged, and the job has not replaced it.
    pub damaged: bool,
    pub report: Option<Installed>,
    pub error: Option<JobError>,
}

/// What a drive keeps about a job.
#[derive(Serialize, Deserialize)]
struct Receipt {
    schema_version: u32,
    id: String,
    started_at: Timestamp,
    state: JobState,
    phase: Phase,
    #[serde(default)]
    damaged: bool,
    report: Option<Installed>,
    error: Option<JobError>,
}

impl Receipt {
    fn of(job: &InstallJob) -> Self {
        let mut report = job.report.clone();
        if let Some(report) = &mut report {
            report.warnings.clear();
        }
        let mut error = job.error.clone();
        if let Some(error) = &mut error {
            error.detail = None;
        }
        Self {
            schema_version: RECEIPT_SCHEMA_VERSION,
            id: job.id.clone(),
            started_at: job.started_at.clone(),
            state: job.state,
            phase: job.phase,
            damaged: job.damaged,
            report,
            error,
        }
    }

    fn read(path: &Path) -> Option<Self> {
        let metadata = fs::symlink_metadata(path).ok()?;
        if !metadata.is_file() || metadata.len() > MAX_RECEIPT_BYTES {
            return None;
        }
        let receipt: Self = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        (receipt.schema_version == RECEIPT_SCHEMA_VERSION).then_some(receipt)
    }

    /// The job as history shows it when no program of ours runs it.
    fn into_job(self, root: &Path) -> InstallJob {
        InstallJob {
            id: self.id,
            drive_root: root.to_path_buf(),
            started_at: self.started_at,
            state: match self.state {
                JobState::Running => JobState::Interrupted,
                ended => ended,
            },
            phase: self.phase,
            bytes_done: 0,
            bytes_total: 0,
            damaged: self.damaged,
            report: self.report,
            error: self.error,
        }
    }
}

struct Job {
    seen: Mutex<InstallJob>,
    ended: Condvar,
    cancel: CancelToken,
    /// Its receipt, and the drive it is on; `None` if the drive could not take one.
    receipt: Option<(Presence, PathBuf)>,
}

impl Job {
    /// The job's state; a panic elsewhere cannot leave it half-changed.
    fn seen(&self) -> MutexGuard<'_, InstallJob> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn progress(&self, progress: Progress) {
        let mut job = self.seen();
        let new_phase = job.phase != progress.phase;
        job.phase = progress.phase;
        job.bytes_done = progress.bytes_done;
        job.bytes_total = progress.bytes_total;
        job.damaged = progress.damaged;
        let snapshot = new_phase.then(|| job.clone());
        drop(job);
        if let Some(job) = snapshot {
            self.keep_receipt(&job);
        }
    }

    fn end(&self, result: Result<Installed, UpdateError>) {
        let mut job = self.seen().clone();
        // A crash writes nothing.
        let silent = matches!(result, Err(UpdateError::Interrupted(_)));
        match result {
            // Whoever cancelled was told that the new version does not become the active one,
            // so this is no failure. From here on it is too late to cancel.
            Err(_) if !silent && self.cancel.close().is_err() => job.state = JobState::Cancelled,
            Ok(report) => {
                job.state = JobState::Completed;
                job.phase = Phase::Activate;
                job.bytes_done = job.bytes_total;
                job.report = Some(report);
            }
            Err(UpdateError::Cancelled) => job.state = JobState::Cancelled,
            Err(UpdateError::Interrupted(_)) => job.state = JobState::Interrupted,
            Err(error) => {
                job.state = JobState::Failed;
                job.error = Some(JobError::from(&error));
            }
        }
        // First the receipt, so that whoever sees the end also finds it in the history.
        if !silent {
            self.keep_receipt(&job);
            self.prune_receipts();
        }
        *self.seen() = job;
        self.ended.notify_all();
    }

    /// Best effort: the outcome of an install does not depend on its receipt. If the drive
    /// is gone, another one may be in its place.
    fn keep_receipt(&self, job: &InstallJob) {
        if let Some((presence, path)) = &self.receipt
            && presence.require().is_ok()
            && let Ok(bytes) = serde_json::to_vec_pretty(&Receipt::of(job))
        {
            let _ = write_atomic(path, &bytes);
        }
    }

    /// Best effort, and only where the drive still is.
    fn prune_receipts(&self) {
        let Some((presence, own)) = &self.receipt else {
            return;
        };
        let Some(dir) = own.parent().filter(|_| presence.require().is_ok()) else {
            return;
        };
        let mut others: Vec<(Option<Timestamp>, PathBuf)> = receipt_files(dir)
            .filter(|path| path != own)
            .map(|path| (Receipt::read(&path).map(|receipt| receipt.started_at), path))
            .collect();
        // One that cannot be read counts as the oldest.
        others.sort();
        let extra = (others.len() + 1).saturating_sub(KEEP_RECEIPTS);
        for (_, path) in others.drain(..extra) {
            let _ = fs::remove_file(path);
        }
    }
}

/// The files in `dir` that have the name of a receipt.
fn receipt_files(dir: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| {
            let id = path.file_name().and_then(|name| name.to_str());
            id.is_some_and(|name| name.starts_with("install_") && name.ends_with(".json"))
        })
}

/// Decides at every checkpoint of a job whether it ends there as if the power had failed.
type Fault = Arc<dyn Fn(Checkpoint) -> Result<(), Interrupted> + Send + Sync>;

/// The install jobs of a program. Copies share the jobs.
#[derive(Clone)]
pub struct InstallJobs {
    config: UpdaterConfig,
    jobs: Arc<Mutex<HashMap<String, Arc<Job>>>>,
    fault: Option<Fault>,
}

impl InstallJobs {
    /// Jobs that install what the keys in `config` signed.
    pub fn new(config: UpdaterConfig) -> Self {
        Self {
            config,
            jobs: Arc::default(),
            fault: None,
        }
    }

    /// Jobs that install what the release keys built into this program signed.
    pub fn builtin() -> Result<Self, UpdateError> {
        Ok(Self::new(UpdaterConfig::builtin()?))
    }

    /// End jobs where `fault` says so, as a crash would (tests).
    pub fn with_faults(
        mut self,
        fault: impl Fn(Checkpoint) -> Result<(), Interrupted> + Send + Sync + 'static,
    ) -> Self {
        self.fault = Some(Arc::new(fault));
        self
    }

    /// Install `source` on the initialized drive at `root` in the background. Fails if
    /// this program is already installing there; an install or update by another program
    /// fails the job instead ([`JobErrorCode::Busy`] both times).
    pub fn start(&self, source: UpdateSource, root: &Path) -> Result<InstallJob, JobError> {
        self.spawn(source, root)
            .map_err(|error| JobError::from(&error))
    }

    fn spawn(&self, source: UpdateSource, root: &Path) -> Result<InstallJob, UpdateError> {
        let paths = open(root)?;
        let updater = Updater::for_host(paths.clone(), self.config.clone())?;
        let other = |error: String| UpdateError::io("cannot start", std::io::Error::other(error));
        let id = EntityId::generate("install").map_err(|error| other(error.to_string()))?;
        let seen = InstallJob {
            id: id.as_str().to_owned(),
            drive_root: paths.root().to_path_buf(),
            started_at: Timestamp::now(),
            state: JobState::Running,
            phase: Phase::default(),
            bytes_done: 0,
            bytes_total: 0,
            damaged: false,
            report: None,
            error: None,
        };
        let mut jobs = self.jobs();
        for running in jobs.values() {
            let running = running.seen();
            if running.state == JobState::Running && running.drive_root == seen.drive_root {
                return Err(UpdateError::Busy {
                    holder: running.id.clone(),
                });
            }
        }
        let presence = Presence::of(&paths)?;
        let receipts = paths.runtime_state().join(RECEIPTS_DIR);
        let job = Arc::new(Job {
            seen: Mutex::new(seen.clone()),
            ended: Condvar::new(),
            cancel: CancelToken::new(),
            receipt: ensure_drive_dir(&paths, &receipts)
                .ok()
                .map(|dir| (presence, dir.join(format!("{}.json", seen.id)))),
        });
        job.keep_receipt(&seen);
        let worker = Arc::clone(&job);
        let fault = self.fault.clone();
        thread::Builder::new()
            .name("aidex-install".into())
            .spawn(move || {
                let result = catch_unwind(AssertUnwindSafe(|| {
                    install(&updater, &source, &worker, fault.as_ref())
                }));
                worker.end(result.unwrap_or_else(|_| {
                    Err(UpdateError::io(
                        "the installation stopped",
                        std::io::Error::other("unexpected error in the program"),
                    ))
                }));
            })
            .map_err(|error| {
                if let Some((_, path)) = &job.receipt {
                    let _ = fs::remove_file(path);
                }
                UpdateError::io("cannot start the installation", error)
            })?;
        jobs.insert(seen.id.clone(), job);
        Ok(seen)
    }

    /// The job as it is now, if this program started it.
    pub fn status(&self, id: &str) -> Option<InstallJob> {
        self.job(id).map(|job| job.seen().clone())
    }

    /// Stop a job. If this returns `true`, it ends soon as [`JobState::Cancelled`] and does
    /// not activate the new version. `false` if it is too late for that, because the new
    /// version is being activated or the job is over, or if there is no such job.
    pub fn cancel(&self, id: &str) -> bool {
        self.job(id)
            .is_some_and(|job| job.seen().state == JobState::Running && job.cancel.cancel())
    }

    /// Wait until the job is over, but no longer than `timeout`, and return it as it is.
    pub fn wait(&self, id: &str, timeout: Duration) -> Option<InstallJob> {
        let job = self.job(id)?;
        let (seen, _) = job
            .ended
            .wait_timeout_while(job.seen(), timeout, |job| job.state == JobState::Running)
            .unwrap_or_else(PoisonError::into_inner);
        Some(seen.clone())
    }

    /// The jobs that ran on the drive at `root`, oldest first. Changes nothing. A receipt
    /// that cannot be read is left out. One without an end belongs to a job that was
    /// interrupted, or that another program is still running.
    pub fn history(&self, root: &Path) -> Result<Vec<InstallJob>, JobError> {
        let paths = open(root).map_err(|error| JobError::from(&error))?;
        let mut history: Vec<InstallJob> = receipt_files(&paths.runtime_state().join(RECEIPTS_DIR))
            .filter_map(|path| Receipt::read(&path))
            .map(|receipt| {
                self.status(&receipt.id)
                    .unwrap_or_else(|| receipt.into_job(paths.root()))
            })
            .collect();
        history.sort_by(|a, b| (&a.started_at, &a.id).cmp(&(&b.started_at, &b.id)));
        Ok(history)
    }

    fn job(&self, id: &str) -> Option<Arc<Job>> {
        self.jobs().get(id).cloned()
    }

    fn jobs(&self) -> MutexGuard<'_, HashMap<String, Arc<Job>>> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The drive at `root`, which was there before: setup initializes it first.
fn open(root: &Path) -> Result<DrivePaths, UpdateError> {
    DrivePaths::open(root).map_err(|error| match error {
        DriveError::InvalidRoot(_) | DriveError::MissingManifest(_) => UpdateError::DriveRemoved,
        other => other.into(),
    })
}

/// The work of a job.
fn install(
    updater: &Updater,
    source: &UpdateSource,
    job: &Job,
    fault: Option<&Fault>,
) -> Result<Installed, UpdateError> {
    let options = ApplyOptions::default();
    // First of all: a program that can install nothing leaves the drive as it is, but for
    // the receipt.
    updater.require_trust(&options)?;
    // Another program may be using the drive, so this must not take over its lock.
    updater.recover_until(false, &job.cancel)?;
    let report = updater.apply_monitored(
        source,
        &options,
        Monitor {
            cancel: &job.cancel,
            progress: &mut |progress| job.progress(progress),
            checkpoint: &mut |checkpoint| fault.map_or(Ok(()), |fault| fault(checkpoint)),
        },
    )?;
    updater.require_startable()?;
    Ok(Installed::from(&report))
}

impl Updater {
    /// Fail unless the launcher is on the drive and would start the active version.
    fn require_startable(&self) -> Result<(), UpdateError> {
        let presence = Presence::of(&self.paths)?;
        let policy = self.policy(false)?;
        resolve_active(&self.paths, self.target, VerifyScope::Critical, &policy)
            .map_err(|error| presence.explain(error.into(), required_free_bytes(0)))?;
        if !steps::launchers_in_place(&self.paths, self.target) {
            return Err(UpdateError::LauncherMissing);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use aidex_bundle::{InstallLock, KeyPair, KeySource, TrustStore};
    use aidex_drive::{InitOptions, init_with};

    use super::*;

    fn job(root: &Path) -> Job {
        let seen = InstallJob {
            id: "install_test".into(),
            drive_root: root.to_path_buf(),
            started_at: Timestamp::now(),
            state: JobState::Running,
            phase: Phase::default(),
            bytes_done: 0,
            bytes_total: 0,
            damaged: false,
            report: None,
            error: None,
        };
        Job {
            seen: Mutex::new(seen),
            ended: Condvar::new(),
            cancel: CancelToken::new(),
            receipt: None,
        }
    }

    #[test]
    fn a_job_that_was_cancelled_in_time_ends_as_cancelled_whatever_else_stopped_it() {
        let errors: [fn() -> UpdateError; 4] = [
            || UpdateError::Cancelled,
            || UpdateError::DriveRemoved,
            || UpdateError::Busy {
                holder: "another program".into(),
            },
            || UpdateError::NoTrustedKey,
        ];
        for error in errors {
            let cancelled = job(Path::new("drive"));
            assert!(cancelled.cancel.cancel());
            cancelled.end(Err(error()));
            let seen = cancelled.seen().clone();
            assert_eq!((seen.state, seen.error), (JobState::Cancelled, None));
        }
        for error in &errors[1..] {
            let failed = job(Path::new("drive"));
            failed.end(Err(error()));
            let expected = JobError::from(&error());
            let seen = failed.seen().clone();
            assert_eq!((seen.state, seen.error), (JobState::Failed, Some(expected)));
            assert!(!failed.cancel.cancel(), "it is over");
        }
    }

    #[test]
    fn a_job_that_is_cancelled_before_it_finds_the_drive_busy_ends_as_cancelled() {
        let root = tempfile::tempdir().unwrap();
        let options = InitOptions {
            require_removable: false,
        };
        init_with(root.path(), options).unwrap();
        let paths = DrivePaths::open(root.path()).unwrap();
        let key = KeyPair::generate("test").unwrap();
        let trust = TrustStore::empty().with_key(key.trusted_key(KeySource::Explicit));
        let updater = Updater::for_host(paths.clone(), UpdaterConfig::new(trust)).unwrap();
        let source = UpdateSource::LocalFile(root.path().join("package.zip"));
        let other = InstallLock::acquire(&paths, "another program").unwrap();
        for cancel in [true, false] {
            let job = job(root.path());
            assert!(!cancel || job.cancel.cancel());
            let result = install(&updater, &source, &job, None);
            assert!(matches!(result, Err(UpdateError::Busy { .. })));
            job.end(result);
            let state = job.seen().state;
            let expected = if cancel {
                JobState::Cancelled
            } else {
                JobState::Failed
            };
            assert_eq!(state, expected);
        }
        drop(other);
    }
}
