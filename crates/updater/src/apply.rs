//! `check` and `apply`: decide → stage → verify → self-test → switch → commit.

use std::{
    fs,
    path::{Path, PathBuf},
};

use aidex_bundle::{
    BundleManifest, CurrentPointer, InstallSource, JournalOperation, JournalState,
    LauncherPlacement, SignatureState, TargetPointer, UPDATE_ID_PREFIX, UpdateJournal, VersionRef,
    archive, layout, pointer_dir, required_free_bytes, steps,
};
use aidex_core::EntityId;
use aidex_events::EventKind;
use serde::{Deserialize, Serialize};

use crate::{
    ApplyOptions, CancelToken, CandidateInfo, Checkpoint, ChecksumStatus, Hook, Monitor, Phase,
    SelfTestReport, UpdateAction, UpdateError, UpdateSource, Updater,
    drive::{Presence, first_write},
    journalled::{Journalled, is_referenced, remove_any},
    monitor::Watch,
    service::Candidate,
    source::{self, Package},
    version::decide,
};

/// What [`Updater::check`] found, without changing anything.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CheckReport {
    pub source: UpdateSource,
    /// The package that was checked (an archive, or an unpacked bundle directory).
    pub package: String,
    pub checksum: ChecksumStatus,
    pub candidate: CandidateInfo,
    pub current: Option<VersionRef>,
    pub previous: Option<VersionRef>,
    /// What applying the package would do.
    pub action: UpdateAction,
}

/// What [`Updater::apply`] did.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ApplyReport {
    pub update_id: EntityId,
    pub action: UpdateAction,
    pub checksum: ChecksumStatus,
    pub candidate: CandidateInfo,
    /// The bundle that was active before.
    pub from: Option<VersionRef>,
    /// The bundle `app/current.json` now selects.
    pub to: VersionRef,
    pub self_test: Option<SelfTestReport>,
    pub launchers: Vec<LauncherPlacement>,
    /// Version directories removed after the commit.
    pub pruned: Vec<String>,
    pub warnings: Vec<String>,
    /// Running processes keep the old binaries; the new version starts on next launch.
    pub restart_required: bool,
}

/// A package that may be used here if its files are intact. They were not looked at yet.
struct Signed {
    checksum: ChecksumStatus,
    manifest: BundleManifest,
    manifest_sha256: String,
    signature: SignatureState,
}

impl Signed {
    fn info(&self) -> CandidateInfo {
        CandidateInfo::new(
            &self.manifest,
            self.manifest_sha256.clone(),
            self.signature.clone(),
        )
    }
}

/// A package staged and verified in `app/staging/<id>/`.
struct Staged {
    dir: PathBuf,
    candidate: Candidate,
}

/// What a failed apply has to know about how far it came.
struct Attempt {
    presence: Presence,
    /// Free space the package needs, for the error when there is not enough.
    required: u64,
    switched: bool,
}

impl Updater {
    /// Stage and verify `source` and report what applying it would do. Nothing is
    /// switched; the staging directory is removed.
    pub fn check(
        &self,
        source: &UpdateSource,
        options: &ApplyOptions,
    ) -> Result<CheckReport, UpdateError> {
        let _gate = self.gate()?;
        let presence = Presence::of(&self.paths)?;
        self.require_trust(options)?;
        let id = EntityId::generate(UPDATE_ID_PREFIX).map_err(|error| {
            UpdateError::io(
                "cannot name the check",
                std::io::Error::other(error.to_string()),
            )
        })?;
        let mut required = required_free_bytes(0);
        let result = self
            .lock(&format!("check {}", id.as_str()), false)
            .and_then(|(_lock, _)| {
                let package = source::locate(source, self.target, &self.config.limits)?;
                required = required_free_bytes(package.unpacked_bytes);
                self.require_space(package.unpacked_bytes)?;
                let staging = self.staging_root()?.join(id.as_str());
                let report = self.check_in(&staging, source, options, &package);
                if presence.require().is_ok() {
                    let _ = remove_any(&staging);
                }
                report
            })
            .map_err(|error| presence.explain(error, required));
        if let Err(error) = &result {
            self.emit_failed(Some(&id), "check", error);
        }
        result
    }

    fn check_in(
        &self,
        staging: &Path,
        source: &UpdateSource,
        options: &ApplyOptions,
        package: &Package,
    ) -> Result<CheckReport, UpdateError> {
        let cancel = CancelToken::new();
        let mut unwatched = |_| {};
        let mut watch = Watch::new(&cancel, &mut unwatched);
        let signed = self.check_package(package, options, &mut watch)?;
        self.stage_and_verify(package, &signed, options, staging, &mut watch)?;
        let pointer = self.load_pointer()?;
        let current = pointer.as_ref().and_then(|p| p.get(self.target)).cloned();
        let action = self.decide(current.as_ref(), &signed, options, &mut watch)?;
        Ok(CheckReport {
            source: source.clone(),
            package: package.path.display().to_string(),
            checksum: signed.checksum,
            candidate: signed.info(),
            current: current.as_ref().map(TargetPointer::current),
            previous: current.and_then(|entry| entry.previous),
            action,
        })
    }

    /// Refuse to look at any package if this build could not trust it anyway.
    pub(crate) fn require_trust(&self, options: &ApplyOptions) -> Result<(), UpdateError> {
        if options.allow_unsigned {
            return Ok(());
        }
        self.config.require_key()
    }

    /// Apply `source`: stage, verify, self-test, switch `app/current.json`, commit,
    /// and prune. Every step is journalled; see the crate documentation.
    pub fn apply(
        &self,
        source: &UpdateSource,
        options: &ApplyOptions,
    ) -> Result<ApplyReport, UpdateError> {
        self.apply_with(source, options, &mut |_| Ok(()))
    }

    /// [`apply`](Self::apply) with a checkpoint hook (fault injection).
    pub fn apply_with(
        &self,
        source: &UpdateSource,
        options: &ApplyOptions,
        hook: Hook<'_>,
    ) -> Result<ApplyReport, UpdateError> {
        self.apply_monitored(
            source,
            options,
            Monitor {
                cancel: &CancelToken::new(),
                progress: &mut |_| {},
                checkpoint: hook,
            },
        )
    }

    /// [`apply`](Self::apply) that reports its progress and can be cancelled until the
    /// new version is activated.
    pub fn apply_monitored(
        &self,
        source: &UpdateSource,
        options: &ApplyOptions,
        monitor: Monitor<'_>,
    ) -> Result<ApplyReport, UpdateError> {
        let _gate = self.gate()?;
        let presence = Presence::of(&self.paths)?;
        self.require_trust(options)?;
        let id = EntityId::generate(UPDATE_ID_PREFIX).map_err(|error| {
            UpdateError::io(
                "cannot name the update",
                std::io::Error::other(error.to_string()),
            )
        })?;
        let mut attempt = Attempt {
            presence,
            required: required_free_bytes(0),
            switched: false,
        };
        let (lock, _) = self
            .lock(&format!("update {}", id.as_str()), false)
            .map_err(|error| attempt.presence.explain(error, attempt.required))?;
        self.ensure_no_pending()?;
        let before = self.load_pointer()?;
        let journal = UpdateJournal::new(
            id.clone(),
            JournalOperation::Apply,
            self.target,
            JournalState::Staging,
            before.clone(),
        );
        let mut op = Journalled::new(journal, self.journal_file(), monitor.checkpoint);
        let mut watch = Watch::new(monitor.cancel, monitor.progress);
        let result = self
            .run_apply(&mut op, source, options, before, &mut watch, &mut attempt)
            .map_err(|error| attempt.presence.explain(error, attempt.required));
        match result {
            Ok(mut report) => {
                // Also what an earlier, killed install left behind.
                self.clean_staging(&mut report.warnings);
                Ok(report)
            }
            Err(UpdateError::Interrupted(checkpoint)) => {
                lock.abandon();
                Err(UpdateError::Interrupted(checkpoint))
            }
            // Nothing may be written or removed where the drive was, also after a cancel.
            // What is on it is recovered when it is back.
            Err(error)
                if matches!(error, UpdateError::DriveRemoved)
                    || attempt.presence.require().is_err() =>
            {
                lock.abandon();
                // Whoever cancelled was told that this ends as cancelled.
                let error = if watch.cancel.is_cancelled() {
                    UpdateError::Cancelled
                } else {
                    UpdateError::DriveRemoved
                };
                self.emit_failed(Some(&id), op.journal.state.as_str(), &error);
                Err(error)
            }
            Err(mut error) => {
                let stage = op.journal.state.as_str();
                self.abort_apply(&mut op, &error, attempt.switched);
                // What cannot be removed now is tried again at the next start.
                self.clean_staging(&mut Vec::new());
                if let UpdateError::LowSpace { available, .. } = &mut error {
                    *available = attempt.presence.available();
                }
                self.emit_failed(Some(&id), stage, &error);
                Err(error)
            }
        }
    }

    /// Who signed the package, for what it is, and whether it arrived whole.
    fn check_package(
        &self,
        package: &Package,
        options: &ApplyOptions,
        watch: &mut Watch<'_>,
    ) -> Result<Signed, UpdateError> {
        let copied = package.unpacked_bytes.saturating_mul(2);
        watch.expect(copied.saturating_add(package.hashed_bytes));
        watch.begin(Phase::Check, package.hashed_bytes)?;
        let policy = self.policy(options.allow_unsigned)?;
        let (manifest, manifest_sha256, signature) =
            package.signed_manifest(self.target, &policy, &self.config.limits)?;
        let checksum = package.check_sums(&mut |bytes| watch.advance(bytes))?;
        Ok(Signed {
            checksum,
            manifest,
            manifest_sha256,
            signature,
        })
    }

    /// Copy the package to `staging` and check the copy, which must be what was `signed`.
    fn stage_and_verify(
        &self,
        package: &Package,
        signed: &Signed,
        options: &ApplyOptions,
        staging: &Path,
        watch: &mut Watch<'_>,
    ) -> Result<Staged, UpdateError> {
        let bytes = package.unpacked_bytes;
        watch.begin(Phase::Copy, bytes)?;
        fs::create_dir(staging).map_err(|error| {
            UpdateError::io(format!("cannot create `{}`", staging.display()), error)
        })?;
        let meter = &mut |bytes| watch.advance(bytes);
        let dir = match &package.install {
            InstallSource::Archive(archive) => archive::extract_archive_metered(
                archive,
                staging,
                &self.config.limits.extract,
                meter,
            ),
            directory => steps::stage(directory, staging, meter),
        }
        .map_err(|error| match UpdateError::from_package(error, &[]) {
            UpdateError::Cancelled => UpdateError::Cancelled,
            _ if !package.path.exists() => UpdateError::SourceNotFound {
                path: package.path.clone(),
            },
            error => error,
        })?;

        watch.begin(Phase::Verify, bytes)?;
        let policy = self.policy(options.allow_unsigned)?;
        let pinned = Some(signed.manifest_sha256.as_str());
        let candidate =
            self.verify_dir(&dir, &policy, pinned, &mut |bytes| watch.advance(bytes))?;
        steps::apply_modes(&dir, candidate.manifest())?;
        Ok(Staged { dir, candidate })
    }

    fn decide(
        &self,
        current: Option<&TargetPointer>,
        signed: &Signed,
        options: &ApplyOptions,
        watch: &mut Watch<'_>,
    ) -> Result<UpdateAction, UpdateError> {
        let manifest = &signed.manifest;
        let action = decide(
            current,
            &manifest.version,
            &signed.manifest_sha256,
            options,
            &mut || {
                current.is_some_and(|entry| {
                    let allow = signed.signature == SignatureState::UnsignedAllowed;
                    let _ = watch.begin(Phase::Check, manifest.total_bytes());
                    self.policy(allow).is_ok_and(|policy| {
                        self.version_path(&entry.dir).is_ok_and(|dir| {
                            let pinned = Some(entry.manifest_sha256.as_str());
                            self.verify_dir(&dir, &policy, pinned, &mut |bytes| {
                                watch.advance(bytes)
                            })
                            .is_ok()
                        })
                    })
                })
            },
        );
        // A comparison that was cancelled says nothing about the installed copy.
        watch.require()?;
        action
    }

    fn run_apply(
        &self,
        op: &mut Journalled<'_>,
        source: &UpdateSource,
        options: &ApplyOptions,
        before: Option<CurrentPointer>,
        watch: &mut Watch<'_>,
        attempt: &mut Attempt,
    ) -> Result<ApplyReport, UpdateError> {
        let id = op.journal.id.clone();
        let package = source::locate(source, self.target, &self.config.limits)?;
        attempt.required = required_free_bytes(package.unpacked_bytes);
        let signed = self.check_package(&package, options, watch)?;
        let manifest = signed.manifest.clone();
        let current = before.as_ref().and_then(|p| p.get(self.target)).cloned();
        let from = current.as_ref().map(TargetPointer::current);
        // Before anything is copied: a version that is there and whole needs no other copy,
        // and so no room for one.
        let action = self.decide(current.as_ref(), &signed, options, watch)?;
        // Reading a whole version takes a while, and a drive that went away meanwhile looks
        // like a damaged one.
        attempt.presence.require()?;
        watch.damaged(action == UpdateAction::Repair);
        if let (UpdateAction::UpToDate, Some(entry)) = (action, &current) {
            watch.cancel.close()?;
            // Reinstalling is how a launcher that was lost comes back.
            let mut warnings = Vec::new();
            let active = self.version_path(&entry.dir)?;
            let launchers = self.place_launchers(&active, &manifest, &mut warnings);
            // Nothing was begun, so a drive too full for this record has nothing to recover.
            let _ = op.finish(
                JournalState::Aborted,
                format!("{} is already active and intact", manifest.version),
            );
            attempt.presence.require()?;
            return Ok(ApplyReport {
                update_id: id,
                action,
                checksum: signed.checksum,
                candidate: signed.info(),
                from,
                to: entry.current(),
                self_test: None,
                launchers,
                pruned: Vec::new(),
                warnings,
                restart_required: false,
            });
        }
        self.require_space(package.unpacked_bytes)?;
        op.enter(JournalState::Staging, Checkpoint::JournalStaging)
            .map_err(first_write)?;
        let staging = self.staging_root()?.join(id.as_str());
        let staged = self.stage_and_verify(&package, &signed, options, &staging, watch)?;
        let candidate = staged.candidate.info();
        self.emit(EventKind::UpdateStaged {
            update_id: id.clone(),
            version: manifest.version.clone(),
            target: manifest.target.to_string(),
        });
        op.checkpoint(Checkpoint::Staged)?;
        watch.require()?;
        steps::preflight_launchers(&self.paths, &staged.dir, &manifest)?;
        op.journal.candidate_version = Some(manifest.version.clone());
        op.journal.signer_key_id = candidate.signature.key_id().map(str::to_owned);
        op.enter(JournalState::Verified, Checkpoint::JournalVerified)?;
        let unsigned = candidate.signature == SignatureState::UnsignedAllowed;
        self.emit(EventKind::UpdateVerified {
            update_id: id.clone(),
            version: manifest.version.clone(),
            signer_key_id: op.journal.signer_key_id.clone(),
            unsigned_allowed: unsigned,
        });

        watch.begin(Phase::Test, 0)?;
        op.enter(JournalState::SelfTest, Checkpoint::JournalSelfTest)?;
        let self_test =
            self.config
                .self_test
                .run_until(&staged.dir, &manifest, self.paths.root(), &|| {
                    watch.cancel.is_cancelled()
                })?;
        op.checkpoint(Checkpoint::SelfTested)?;

        // Switching: decide the version directory, record it, commit it, switch.
        attempt.presence.require()?;
        let versions = self.paths.ensure_dir(&layout::versions_dir(&self.paths))?;
        let plan = steps::plan_commit(&versions, &staged.candidate.bundle, &mut |bytes| {
            watch.advance(bytes)
        })?;
        watch.begin(Phase::Activate, 0)?;
        watch.cancel.close()?;
        let to = VersionRef {
            version: manifest.version.clone(),
            dir: pointer_dir(plan.name()),
            manifest_sha256: staged.candidate.bundle.manifest_sha256.clone(),
        };
        op.journal.to = Some(to.clone());
        op.journal.created_version_dir = !plan.is_reuse();
        op.enter(JournalState::Switching, Checkpoint::JournalSwitching)?;
        attempt.presence.require()?;
        steps::execute_commit(&staged.dir, &versions, &plan)?;
        op.checkpoint(Checkpoint::VersionCommitted)?;
        attempt.presence.require()?;

        let mut pointer = self.load_pointer()?.unwrap_or_default();
        match (action, current) {
            // A repair keeps the recorded rollback candidate (the damaged copy is not one).
            (UpdateAction::Repair, Some(entry)) => {
                pointer.targets.insert(
                    self.target.as_str().to_owned(),
                    TargetPointer {
                        version: to.version.clone(),
                        dir: to.dir.clone(),
                        manifest_sha256: to.manifest_sha256.clone(),
                        previous: entry.previous,
                    },
                );
            }
            _ => pointer.switch(self.target, to.clone()),
        }
        op.write_pointer(&pointer, &self.pointer_file())?;
        attempt.switched = true;
        watch.damaged(false);
        attempt.presence.require()?;
        self.emit(EventKind::UpdateSwitched {
            update_id: id.clone(),
            operation: JournalOperation::Apply.as_str().to_owned(),
            from_version: from.as_ref().map(|from| from.version.clone()),
            to_version: to.version.clone(),
        });

        // Committed: everything below is best effort and idempotent.
        let mut warnings = Vec::new();
        if unsigned {
            warnings.push(
                "the package is UNSIGNED and was accepted only because allow_unsigned was set; the launcher refuses it unless AIDEX_ALLOW_UNSIGNED=1".into(),
            );
        }
        let installed = versions.join(plan.name());
        let launchers = self.place_launchers(&installed, &manifest, &mut warnings);
        op.checkpoint(Checkpoint::LaunchersPlaced)?;
        self.copy_provenance(&installed, plan.name(), &mut warnings);
        if let Err(error) = op.finish(
            JournalState::Committed,
            format!("{} is active ({})", to.version, to.dir),
        ) {
            warnings.push(format!(
                "the update journal could not be finalized ({error}); recovery completes it on the next daemon start"
            ));
        }
        op.checkpoint(Checkpoint::JournalCommitted)?;
        let _ = remove_any(&staging);
        let pruned = self.prune(&pointer, id.as_str(), &mut warnings);
        op.checkpoint(Checkpoint::Pruned)?;
        // Everything above only warns, so say it here if the drive went away meanwhile.
        attempt.presence.require()?;
        Ok(ApplyReport {
            update_id: id,
            action,
            checksum: signed.checksum,
            candidate,
            from,
            to,
            self_test: Some(self_test),
            launchers,
            pruned,
            warnings,
            restart_required: true,
        })
    }

    /// Undo a failed apply that did not reach the pointer switch: remove the version
    /// directory it created and its staging directory, and close the journal.
    fn abort_apply(&self, op: &mut Journalled<'_>, error: &UpdateError, switched: bool) {
        if switched {
            // Cannot happen (post-switch steps only warn), but never undo a switch here.
            let _ = op.finish(
                JournalState::Committed,
                format!("committed with error: {error}"),
            );
            return;
        }
        let mut warnings = Vec::new();
        if op.journal.state == JournalState::Switching
            && op.journal.created_version_dir
            && let Some(name) = op
                .journal
                .to
                .as_ref()
                .and_then(|to| to.dir_name().ok().map(str::to_owned))
        {
            let pointer = self.load_pointer().ok().flatten();
            let referenced = pointer.is_some_and(|pointer| is_referenced(&pointer, &name));
            if !referenced
                && let Err(error) = self.remove_version_dir(&name, op.journal.id.as_str())
            {
                warnings.push(error.to_string());
            }
        }
        if let Ok(root) = self.staging_root() {
            let _ = remove_any(&root.join(op.journal.id.as_str()));
        }
        let mut outcome = match error {
            UpdateError::Cancelled => "cancelled".to_owned(),
            _ => format!("refused: {error}"),
        };
        for warning in warnings {
            outcome.push_str("; ");
            outcome.push_str(&warning);
        }
        let _ = op.finish(JournalState::Aborted, outcome);
    }
}
