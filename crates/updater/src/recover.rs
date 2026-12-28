//! `recover`: bring the drive back to a valid state after a crash or power loss.
//!
//! Runs when the daemon starts (before it serves requests) and before every install job.
//! It takes the drive's lock, so it never touches what a running operation is doing, and
//! removes a leftover `app/update.lock`, temporary files of interrupted atomic writes
//! (`.current.json.*`, `.update-journal.json.*`), and staging directories. Then it looks
//! at the journal:
//!
//! | Journal state | Recovery |
//! | --- | --- |
//! | none, `committed`, `aborted` | nothing to undo |
//! | `staging`, `verified`, `self_test` | the pointer was never touched: roll back (restore `before` if it differs, remove staging) |
//! | `switching`, pointer selects `to` and `to` verifies | roll forward: place launchers, copy provenance, mark `committed`, prune |
//! | `switching`, pointer selects `to`, whose signer this program does not know | nothing: only a program that knows the signer can tell whether `to` is whole ([`UpdateError::RecoveryUntrusted`]) |
//! | `switching`, anything else | roll back: restore the target's `before` entry (or the whole `before` pointer if `current.json` is unreadable), remove the version directory the operation created |
//! | unreadable journal | set it aside as `update-journal.json.corrupt-<ms>`; the pointer is left as is |
//!
//! In every other case `app/current.json` ends up selecting either the version that was
//! active before the operation or the new, fully verified one.

use std::{fs, path::PathBuf};

use aidex_bundle::{
    BundleError, CurrentPointer, JOURNAL_FILE_NAME, JournalOperation, JournalState,
    LOCK_RECORD_FILE_NAME, POINTER_FILE_NAME, SignatureError, UpdateJournal, VersionRef, layout,
    required_free_bytes, stale_temporaries,
};
use aidex_core::{EntityId, Timestamp};
use aidex_drive::occupied_bytes;
use aidex_events::EventKind;
use serde::{Deserialize, Serialize};

use crate::{
    CancelToken, UpdateError, Updater, drive::Presence, journalled::is_referenced,
    service::Candidate,
};

/// What recovery did.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryOutcome {
    /// No unfinished operation (leftovers may still have been removed).
    Clean,
    /// An interrupted operation was undone; the previous bundle is active.
    RolledBack,
    /// An operation interrupted after its pointer switch was completed.
    RolledForward,
    /// The journal was unreadable and was set aside.
    JournalSetAside,
}

/// The result of [`Updater::recover`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RecoveryReport {
    pub outcome: RecoveryOutcome,
    pub update_id: Option<EntityId>,
    pub operation: Option<JournalOperation>,
    /// The step the interrupted operation was in.
    pub interrupted_state: Option<JournalState>,
    /// The bundle the pointer selects for the target afterwards.
    pub active: Option<VersionRef>,
    /// Whether `app/current.json` was rewritten to the pre-operation pointer.
    pub restored_pointer: bool,
    /// Leftovers removed (relative to `app/`).
    pub removed: Vec<String>,
    pub warnings: Vec<String>,
}

impl RecoveryReport {
    fn new() -> Self {
        Self {
            outcome: RecoveryOutcome::Clean,
            update_id: None,
            operation: None,
            interrupted_state: None,
            active: None,
            restored_pointer: false,
            removed: Vec::new(),
            warnings: Vec::new(),
        }
    }
}

impl Updater {
    /// Recover from an interrupted install, update, or rollback (see the module docs).
    /// [`UpdateError::Busy`] if one is running. The caller must be the program that owns
    /// the drive (the daemon at its start): where the file system has no locks, nothing
    /// else tells a crashed operation from a running one.
    pub fn recover(&self) -> Result<RecoveryReport, UpdateError> {
        self.recover_until(true, &CancelToken::new())
    }

    /// [`recover`](Self::recover) for a caller that may not be `alone` on the drive. A
    /// `cancel` while a version is read ends it with [`UpdateError::Cancelled`] and changes
    /// nothing about that version, so the next one starts over.
    pub(crate) fn recover_until(
        &self,
        alone: bool,
        cancel: &CancelToken,
    ) -> Result<RecoveryReport, UpdateError> {
        let _gate = self.gate()?;
        let presence = Presence::of(&self.paths)?;
        let result = self
            .lock("recovery", alone)
            .and_then(|(lock, left_behind)| {
                let report = self.run_recover(&presence, cancel, left_behind);
                presence.release(lock);
                // A drive that went away has nothing on it that could be missed.
                report.and_then(|report| presence.require().map(|()| report))
            })
            .map_err(|error| presence.explain(error, required_free_bytes(0)));
        if let Err(error) = &result {
            self.emit_failed(None, "recover", error);
        }
        result
    }

    /// The room that recovery gives back on the drive: what a killed operation staged, and
    /// the version it created without making it the active one. Changes nothing.
    pub fn leftover_bytes(&self) -> u64 {
        let staging = self.paths.app().join(layout::STAGING_DIR);
        let staged = self
            .staging_leftovers()
            .into_iter()
            .map(|name| staging.join(name));
        staged
            .chain(self.abandoned_version())
            .map(|path| occupied_bytes(&path))
            .fold(0, u64::saturating_add)
    }

    /// The version directory that [`roll_back`](Self::roll_back) would remove. One that the
    /// pointer selects is not counted, although it is removed too if it is damaged: only
    /// recovery itself reads it.
    fn abandoned_version(&self) -> Option<PathBuf> {
        let journal = UpdateJournal::load(&self.journal_file()).ok()??;
        if journal.state.is_terminal() || !journal.created_version_dir {
            return None;
        }
        let to = journal.to?;
        let name = to.dir_name().ok()?;
        let pointer = self.load_pointer().ok().flatten().or(journal.before);
        let referenced = pointer.is_some_and(|pointer| is_referenced(&pointer, name));
        (!referenced).then(|| layout::versions_dir(&self.paths).join(name))
    }

    fn run_recover(
        &self,
        presence: &Presence,
        cancel: &CancelToken,
        left_behind: Option<String>,
    ) -> Result<RecoveryReport, UpdateError> {
        let app = self.paths.app();
        let mut report = RecoveryReport::new();
        if let Some(holder) = left_behind {
            report
                .removed
                .push(format!("{LOCK_RECORD_FILE_NAME} ({holder})"));
        }
        for name in [POINTER_FILE_NAME, JOURNAL_FILE_NAME] {
            let leftovers = stale_temporaries(&app, name).map_err(|error| {
                UpdateError::io(format!("cannot list `{}`", app.display()), error)
            })?;
            for path in leftovers {
                presence.require()?;
                match fs::remove_file(&path) {
                    Ok(()) => report.removed.push(file_name(&path)),
                    Err(error) => report
                        .warnings
                        .push(format!("cannot remove `{}`: {error}", path.display())),
                }
            }
        }
        let journal_file = self.journal_file();
        let journal = match UpdateJournal::load(&journal_file) {
            Ok(journal) => journal,
            Err(BundleError::Journal { .. }) => {
                presence.require()?;
                let aside = app.join(format!(
                    "{JOURNAL_FILE_NAME}.corrupt-{}",
                    Timestamp::now().unix_millis()
                ));
                fs::rename(&journal_file, &aside).map_err(|error| {
                    UpdateError::io(
                        format!("cannot set `{}` aside", journal_file.display()),
                        error,
                    )
                })?;
                report.outcome = RecoveryOutcome::JournalSetAside;
                report.warnings.push(format!(
                    "the update journal was unreadable and was kept as `{}`",
                    file_name(&aside)
                ));
                self.finish_clean(presence, &mut report)?;
                return Ok(report);
            }
            Err(error) => return Err(error.into()),
        };
        let Some(mut journal) = journal.filter(|journal| !journal.state.is_terminal()) else {
            self.finish_clean(presence, &mut report)?;
            return Ok(report);
        };
        report.update_id = Some(journal.id.clone());
        report.operation = Some(journal.operation);
        report.interrupted_state = Some(journal.state);
        let switched = self.switched_to(&journal, cancel)?;
        // Reading a whole version takes a while, and a drive that went away meanwhile looks
        // like a damaged one.
        presence.require()?;
        match switched {
            Some((to, candidate)) => {
                self.roll_forward(presence, &mut journal, to, &candidate, &mut report)?;
            }
            None => self.roll_back(presence, &mut journal, &mut report)?,
        }
        Ok(report)
    }

    fn finish_clean(
        &self,
        presence: &Presence,
        report: &mut RecoveryReport,
    ) -> Result<(), UpdateError> {
        presence.require()?;
        let removed = self.clean_staging(&mut report.warnings);
        report.removed.extend(removed);
        report.active = self
            .load_pointer()
            .ok()
            .flatten()
            .and_then(|pointer| pointer.get(self.target).map(|entry| entry.current()));
        Ok(())
    }

    /// The journal's `to` bundle, if the pointer selects it and it verifies. `None` means
    /// that it is not the active version or not whole, so it may be undone. Fails if this
    /// program cannot tell.
    fn switched_to(
        &self,
        journal: &UpdateJournal,
        cancel: &CancelToken,
    ) -> Result<Option<(VersionRef, Candidate)>, UpdateError> {
        let Some(to) = journal
            .to
            .clone()
            .filter(|_| journal.state == JournalState::Switching)
        else {
            return Ok(None);
        };
        let Ok(Some(pointer)) = self.load_pointer() else {
            return Ok(None);
        };
        let selected = pointer.get(self.target).is_some_and(|entry| {
            entry.dir == to.dir && entry.manifest_sha256 == to.manifest_sha256
        });
        let (true, Ok(dir)) = (selected, self.version_path(&to.dir)) else {
            return Ok(None);
        };
        // An unsigned bundle was accepted only through the development opt-in; keeping
        // the pointer is harmless because the launcher still refuses it without one.
        let policy = self.policy(journal.signer_key_id.is_none())?;
        match self.verify_dir(&dir, &policy, Some(&to.manifest_sha256), &mut |_| {
            !cancel.is_cancelled()
        }) {
            Ok(candidate) => Ok(Some((to, candidate))),
            // Not read to its end, which says nothing about the version either.
            Err(UpdateError::Cancelled) => Err(UpdateError::Cancelled),
            // Another program accepted this very signer. Not knowing it says nothing
            // about the version, which may be the only one on the drive.
            Err(UpdateError::Signature(SignatureError::UnknownKey { key_id }))
                if journal.signer_key_id.as_ref() == Some(&key_id) =>
            {
                Err(UpdateError::RecoveryUntrusted { key_id })
            }
            Err(_) => Ok(None),
        }
    }

    fn roll_forward(
        &self,
        presence: &Presence,
        journal: &mut UpdateJournal,
        to: VersionRef,
        candidate: &Candidate,
        report: &mut RecoveryReport,
    ) -> Result<(), UpdateError> {
        let dir = self.version_path(&to.dir)?;
        self.place_launchers(&dir, candidate.manifest(), &mut report.warnings);
        if journal.operation == JournalOperation::Apply
            && let Ok(name) = to.dir_name()
        {
            self.copy_provenance(&dir, name, &mut report.warnings);
        }
        journal.finish(
            JournalState::Committed,
            format!(
                "recovered: completed the interrupted {} to {}",
                journal.operation.as_str(),
                to.version
            ),
        );
        presence.require()?;
        journal.store(&self.journal_file())?;
        let from_version = journal
            .before
            .as_ref()
            .and_then(|before| before.get(self.target))
            .map(|entry| entry.version.clone());
        match journal.operation {
            JournalOperation::Apply => self.emit(EventKind::UpdateSwitched {
                update_id: journal.id.clone(),
                operation: JournalOperation::Apply.as_str().to_owned(),
                from_version,
                to_version: to.version.clone(),
            }),
            JournalOperation::Rollback => self.emit(EventKind::UpdateRolledBack {
                update_id: journal.id.clone(),
                from_version,
                to_version: Some(to.version.clone()),
                reason: "requested (completed by recovery)".into(),
            }),
        }
        presence.require()?;
        let removed = self.clean_staging(&mut report.warnings);
        report.removed.extend(removed);
        if journal.operation == JournalOperation::Apply
            && let Ok(Some(pointer)) = self.load_pointer()
        {
            let tag = journal.id.as_str();
            let pruned = self.prune(&pointer, tag, presence, &mut report.warnings);
            report
                .removed
                .extend(pruned.into_iter().map(|name| format!("versions/{name}")));
        }
        report.outcome = RecoveryOutcome::RolledForward;
        report.active = Some(to);
        Ok(())
    }

    fn roll_back(
        &self,
        presence: &Presence,
        journal: &mut UpdateJournal,
        report: &mut RecoveryReport,
    ) -> Result<(), UpdateError> {
        let target_key = self.target.as_str().to_owned();
        let before_entry = journal
            .before
            .as_ref()
            .and_then(|before| before.get(self.target))
            .cloned();
        let pointer_file = self.pointer_file();
        let restored = match CurrentPointer::load(&pointer_file) {
            Ok(Some(mut pointer)) => {
                if pointer.get(self.target) != before_entry.as_ref() {
                    match &before_entry {
                        Some(entry) => {
                            pointer.targets.insert(target_key, entry.clone());
                        }
                        None => {
                            pointer.targets.remove(&target_key);
                        }
                    }
                    pointer.store(&pointer_file)?;
                    report.restored_pointer = true;
                }
                Some(pointer)
            }
            Ok(None) => match &journal.before {
                Some(before) => {
                    before.store(&pointer_file)?;
                    report.restored_pointer = true;
                    Some(before.clone())
                }
                None => None,
            },
            Err(_) => {
                // current.json is unreadable (a filesystem that tore the rename):
                // restore the whole pointer recorded before the operation.
                match &journal.before {
                    Some(before) => before.store(&pointer_file)?,
                    None => fs::remove_file(&pointer_file).map_err(|error| {
                        UpdateError::io(
                            format!("cannot remove `{}`", pointer_file.display()),
                            error,
                        )
                    })?,
                }
                report.restored_pointer = true;
                journal.before.clone()
            }
        };
        presence.require()?;
        if journal.created_version_dir
            && let Some(name) = journal
                .to
                .as_ref()
                .and_then(|to| to.dir_name().ok().map(str::to_owned))
        {
            let referenced = restored
                .as_ref()
                .is_some_and(|pointer| is_referenced(pointer, &name));
            if !referenced {
                match self.remove_version_dir(&name, journal.id.as_str()) {
                    Ok(()) => report.removed.push(format!("versions/{name}")),
                    Err(error) => report.warnings.push(error.to_string()),
                }
            }
        }
        let removed = self.clean_staging(&mut report.warnings);
        report.removed.extend(removed);
        let interrupted = journal.state;
        journal.finish(
            JournalState::Aborted,
            format!(
                "recovered: rolled back the {} interrupted during `{}`",
                journal.operation.as_str(),
                interrupted.as_str()
            ),
        );
        presence.require()?;
        journal.store(&self.journal_file())?;
        self.emit(EventKind::UpdateRolledBack {
            update_id: journal.id.clone(),
            from_version: journal
                .to
                .as_ref()
                .map(|to| to.version.clone())
                .or_else(|| journal.candidate_version.clone()),
            to_version: before_entry.as_ref().map(|entry| entry.version.clone()),
            reason: format!("interrupted during {}", interrupted.as_str()),
        });
        report.outcome = RecoveryOutcome::RolledBack;
        report.active = before_entry.map(|entry| entry.current());
        Ok(())
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use aidex_bundle::{Target, TrustStore, pointer_dir, sha256_hex};
    use aidex_drive::{DrivePaths, InitOptions, init_with};

    use super::*;
    use crate::UpdaterConfig;

    /// An update that was interrupted after its version became the active one.
    fn interrupted(root: &Path) -> (Updater, CurrentPointer) {
        let options = InitOptions {
            require_removable: false,
        };
        init_with(root, options).unwrap();
        let paths = DrivePaths::open(root).unwrap();
        let config = UpdaterConfig::new(TrustStore::empty());
        let updater = Updater::new(paths, Target::LinuxX64, config);
        let to = VersionRef {
            version: "0.1.0".into(),
            dir: pointer_dir("0.1.0-linux-x64"),
            manifest_sha256: sha256_hex(b""),
        };
        let mut pointer = CurrentPointer::default();
        pointer.switch(updater.target, to.clone());
        fs::create_dir_all(updater.paths.app()).unwrap();
        pointer.store(&updater.pointer_file()).unwrap();
        let mut journal = UpdateJournal::new(
            EntityId::generate(aidex_bundle::UPDATE_ID_PREFIX).unwrap(),
            JournalOperation::Apply,
            updater.target,
            JournalState::Switching,
            None,
        );
        journal.to = Some(to);
        journal.store(&updater.journal_file()).unwrap();
        (updater, pointer)
    }

    #[test]
    fn a_drive_that_goes_away_during_recovery_is_not_rolled_back() {
        let root = tempfile::tempdir().unwrap();
        let (updater, pointer) = interrupted(root.path());
        let presence = Presence::of(&updater.paths).unwrap();
        let manifest = root.path().join(aidex_drive::MANIFEST_FILE_NAME);
        let content = fs::read(&manifest).unwrap();
        fs::remove_file(&manifest).unwrap();
        let cancel = CancelToken::new();
        let error = updater.run_recover(&presence, &cancel, None).unwrap_err();
        assert!(matches!(error, UpdateError::DriveRemoved), "{error}");
        assert_eq!(updater.load_pointer().unwrap(), Some(pointer));

        // It is back, and its version really is missing.
        fs::write(&manifest, content).unwrap();
        let report = updater.recover().unwrap();
        assert_eq!(report.outcome, RecoveryOutcome::RolledBack);
    }
}
