//! Installing: check everything that can be checked first, prepare the target, and run the
//! signed install in the background.

use crate::{
    error::SetupError,
    launch,
    package::{self, PackageDetails},
    target::{self, Target, TargetInspection},
};
use aidex_bundle::Target as Host;
use aidex_core::ServiceErrorCode;
use aidex_drive::DrivePaths;
use aidex_updater::{
    jobs::{InstallJob, InstallJobs, JobErrorCode, JobState},
    UpdateAction, UpdateError, UpdateSource, Updater, UpdaterConfig,
};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError},
    time::{Duration, Instant},
};

/// `check_install`: what installing a package on a target would do, and what is in the way.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InstallPlan {
    pub target: TargetInspection,
    pub package: Option<PackageDetails>,
    /// `install`, `upgrade`, or `up_to_date` for the version that is there already: it is
    /// checked, and repaired if it is damaged.
    pub action: Option<UpdateAction>,
    /// The package is another build of the version that is there already. It replaces that
    /// one only if it is damaged.
    pub other_build: bool,
    /// Free space at the target, with the room that the next install gets back there by
    /// deleting what an interrupted one left.
    pub free_bytes: Option<u64>,
    /// Nothing is installed while there is one.
    pub problems: Vec<Problem>,
}

/// Something that has to be settled before an install.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Problem {
    pub check: Check,
    pub error: SetupError,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    Target,
    Package,
    Version,
    Space,
}

/// The state of a running Setup. Copies share it.
#[derive(Clone)]
pub struct Setup {
    config: UpdaterConfig,
    jobs: InstallJobs,
    /// The user's folder for application data, if the computer has one.
    local_data: Option<PathBuf>,
    /// The last job that was started. Held while one is being started.
    last_job: Arc<Mutex<Option<String>>>,
}

impl Setup {
    /// Setup that installs what the keys in `config` signed.
    pub fn new(config: UpdaterConfig, local_data: Option<PathBuf>) -> Self {
        Self {
            jobs: InstallJobs::new(config.clone()),
            config,
            local_data,
            last_job: Arc::default(),
        }
    }

    pub fn config(&self) -> &UpdaterConfig {
        &self.config
    }

    pub fn inspect(&self, target: &Target) -> Result<TargetInspection, SetupError> {
        target::inspect(target, self.local_data.as_deref())
    }

    /// Check the target, the signature, the version, and the free space. Writes nothing.
    pub fn check(&self, target: &Target, package: &Path) -> Result<InstallPlan, SetupError> {
        let target = self.inspect(target)?;
        let mut problems = Vec::new();
        let mut problem = |check, error| problems.push(Problem { check, error });

        if let Some(error) = target.problem() {
            problem(Check::Target, error);
        }

        let paths = target
            .health
            .as_ref()
            .and_then(|_| DrivePaths::open(&target.root).ok());
        let leftovers = paths.as_ref().map_or(0, |paths| self.leftovers(paths));
        let free_bytes = target
            .volume
            .free_bytes
            .map(|free| free.saturating_add(leftovers));
        let info = package::inspect(package, &self.config, paths.as_ref())
            .map_err(|error| problem(Check::Package, error))
            .ok();
        let mut action = None;
        let mut other_build = false;
        if let Some(info) = &info {
            let active = paths
                .as_ref()
                .zip(Host::host())
                .and_then(|(paths, host)| target::active_version(paths, host));
            match info.action_over(active.as_ref()) {
                Ok(found) => {
                    action = Some(found);
                    other_build = found == UpdateAction::UpToDate
                        && active.is_some_and(|active| {
                            active.manifest_sha256 != info.candidate.manifest_sha256
                        });
                }
                Err(error) => problem(Check::Version, version_problem(error)),
            }
            // The version that is there already is only read, unless it is damaged. Whether
            // it is, and then also whether there is room, turns out while installing.
            let copies = action != Some(UpdateAction::UpToDate);
            if let Some(free) = free_bytes.filter(|_| copies) {
                if free < info.required_free_bytes {
                    let error = SetupError::low_space(info.required_free_bytes, free);
                    problem(Check::Space, error);
                }
            }
        }
        Ok(InstallPlan {
            package: info.as_ref().map(PackageDetails::from),
            action,
            other_build,
            free_bytes,
            target,
            problems,
        })
    }

    /// The room at `paths` that the next install makes before it copies anything.
    fn leftovers(&self, paths: &DrivePaths) -> u64 {
        Updater::for_host(paths.clone(), self.config.clone())
            .map_or(0, |updater| updater.leftover_bytes())
    }

    /// Check again, prepare the target, and start installing. Nothing is written to a target
    /// that fails a check.
    pub fn start(&self, target: &Target, package: &Path) -> Result<InstallJob, SetupError> {
        let mut last_job = self.last_job();
        if self.running(&last_job).is_some() {
            return Err(SetupError::job(JobErrorCode::Busy));
        }
        if let Some(problem) = self.check(target, package)?.problems.into_iter().next() {
            return Err(problem.error);
        }
        let source = UpdateSource::from_path(package)?;
        let root = target::prepare(target, self.local_data.as_deref())?;
        let job = self.jobs.start(source, &root)?;
        *last_job = Some(job.id.clone());
        Ok(shown(job))
    }

    pub fn status(&self, id: &str) -> Result<InstallJob, SetupError> {
        self.jobs.status(id).map(shown).ok_or_else(|| {
            SetupError::new(
                ServiceErrorCode::NotFound,
                "unknown_install",
                "Setup does not know this installation.",
            )
        })
    }

    /// The install that is running, for a window that was loaded again.
    pub fn current(&self) -> Option<InstallJob> {
        self.running(&self.last_job())
    }

    /// Whether closing Setup now would interrupt an install. Never waits.
    pub fn is_busy(&self) -> bool {
        match self.last_job.try_lock() {
            Ok(last_job) => self.running(&last_job).is_some(),
            // One is just being started.
            Err(TryLockError::WouldBlock) => true,
            Err(TryLockError::Poisoned(last_job)) => self.running(&last_job.into_inner()).is_some(),
        }
    }

    /// Stop an install; `false` if it is too late for that.
    pub fn cancel(&self, id: &str) -> bool {
        self.jobs.cancel(id)
    }

    /// Cancel the running install and wait until the target is in order again, or, if it is
    /// too late to cancel, until the install is over.
    pub fn stop(&self, patience: Duration) {
        let deadline = Instant::now() + patience;
        while let Some(job) = self.current() {
            self.jobs.cancel(&job.id);
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            self.jobs.wait(&job.id, left);
        }
    }

    /// Open the AiDEX that the finished job `id` installed.
    pub fn launch(&self, id: &str) -> Result<(), SetupError> {
        let job = self.status(id)?;
        if job.state != JobState::Completed {
            return Err(SetupError::new(
                ServiceErrorCode::Conflict,
                "not_installed",
                "AiDEX is not installed yet.",
            ));
        }
        launch::open(&job.drive_root)
    }

    fn running(&self, last_job: &Option<String>) -> Option<InstallJob> {
        let job = self.jobs.status(last_job.as_ref()?)?;
        (job.state == JobState::Running).then(|| shown(job))
    }

    fn last_job(&self) -> MutexGuard<'_, Option<String>> {
        self.last_job.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The job with the name of its target that the user knows.
fn shown(mut job: InstallJob) -> InstallJob {
    job.drive_root = target::display_path(&job.drive_root).into();
    job
}

fn version_problem(error: UpdateError) -> SetupError {
    let newer = match &error {
        UpdateError::Downgrade { current, candidate } => Some(format!(
            "AiDEX {current} is already there, which is newer than {candidate}."
        )),
        _ => None,
    };
    let mut problem = SetupError::from(error);
    if let Some(message) = newer {
        problem.message = message;
    }
    problem
}
