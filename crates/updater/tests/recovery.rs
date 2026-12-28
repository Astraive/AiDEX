//! Power loss at every step of an update and of a rollback, with torn writes: recovery
//! always ends with either the old or the new version active and fully verified, no
//! half-written `current.json`, no staging, temporary files, or lock left behind, and
//! the drive ready for the next update.

mod common;

use std::{fs, io::Write};

use aidex_bundle::{
    InstallSource, InstallStep, JournalState, KeyPair, SIGNATURE_FILE_NAME, SignaturePolicy,
    TrustStore, UpdateJournal, install_signed, journal_path, layout, revocations_path,
};
use aidex_drive::occupied_bytes;
use aidex_updater::{
    ApplyOptions, Checkpoint, Interrupted, RecoveryOutcome, RollbackOptions, UpdateError,
    UpdateSource,
};
use common::{Fixture, Spec, host};

/// Simulated debris of writes torn by the power loss: partial temporary files of the
/// pointer and the journal (the names `write_atomic` uses), and a half-extracted file
/// in the staging directory.
fn tear(fixture: &Fixture, checkpoint: Checkpoint) {
    let app = fixture.root().join("app");
    fs::write(
        app.join(".current.json.tmp-999-1"),
        b"{\"schema_version\":1,\"tar",
    )
    .unwrap();
    fs::write(app.join(".update-journal.json.tmp-999-2"), b"{\"schema_").unwrap();
    if checkpoint == Checkpoint::PointerWritten {
        // Truncate the real pending pointer write as well.
        for entry in fs::read_dir(&app).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(".current.json.tmp-") && !name.ends_with("-999-1") {
                fs::write(entry.path(), b"{\"schema_version\":1,").unwrap();
            }
        }
    }
    if let Some(staging) = fs::read_dir(app.join("staging"))
        .ok()
        .and_then(|mut entries| entries.next())
        .and_then(Result::ok)
        && staging.file_type().unwrap().is_dir()
    {
        fs::write(staging.path().join("half-written.part"), b"partial").unwrap();
    }
}

fn assert_recovered(fixture: &Fixture, expected: &str, context: &str) {
    assert_eq!(
        fixture.active_version().as_deref(),
        Some(expected),
        "{context}: active version"
    );
    assert!(
        fixture.staging_entries().is_empty(),
        "{context}: staging {:?}",
        fixture.staging_entries()
    );
    assert_eq!(
        fixture.app_files(),
        ["current.json", "update-journal.json"],
        "{context}: app files"
    );
    let journal = UpdateJournal::load(&journal_path(&fixture.paths()))
        .unwrap()
        .unwrap();
    assert!(
        journal.state.is_terminal(),
        "{context}: journal {:?}",
        journal.state
    );
    // Every version directory left is referenced by the pointer.
    let pointer = fixture.pointer().unwrap();
    let entry = pointer.get(host()).unwrap();
    for name in fixture.version_dirs() {
        let dir = format!("versions/{name}");
        assert!(
            entry.dir == dir || entry.previous.as_ref().is_some_and(|p| p.dir == dir),
            "{context}: stray {dir}"
        );
    }
}

#[test]
fn power_loss_at_every_apply_step_recovers_the_old_or_the_new_version() {
    for checkpoint in Checkpoint::APPLY {
        let context = checkpoint.as_str();
        let fixture = Fixture::new();
        fixture.install("0.1.0");
        let before = fixture.pointer_bytes();
        let v2 = fixture.package("v2", &Spec::new("0.2.0"));
        let error = fixture
            .updater()
            .apply_with(
                &UpdateSource::LocalFile(v2.clone()),
                &ApplyOptions::default(),
                &mut |cp| {
                    if cp == checkpoint {
                        tear(&fixture, cp);
                        Err(Interrupted)
                    } else {
                        Ok(())
                    }
                },
            )
            .unwrap_err();
        assert!(
            matches!(error, UpdateError::Interrupted(cp) if cp == checkpoint),
            "{context}: {error}"
        );
        // Before recovery, the launcher already sees a whole old or new pointer.
        let seen = fixture
            .active_version()
            .expect("a valid version before recovery");
        assert!(seen == "0.1.0" || seen == "0.2.0", "{context}: {seen}");

        // "Restart": a new updater, as the daemon would create on start.
        let report = fixture.updater().recover().unwrap();
        let expected = if checkpoint.after_switch() {
            "0.2.0"
        } else {
            "0.1.0"
        };
        assert_recovered(&fixture, expected, context);
        let outcome = match checkpoint {
            Checkpoint::JournalCommitted | Checkpoint::Pruned => RecoveryOutcome::Clean,
            Checkpoint::PointerSwitched | Checkpoint::LaunchersPlaced => {
                RecoveryOutcome::RolledForward
            }
            _ => RecoveryOutcome::RolledBack,
        };
        assert_eq!(report.outcome, outcome, "{context}: {report:?}");
        if outcome == RecoveryOutcome::RolledBack {
            assert_eq!(
                fixture.pointer_bytes(),
                before,
                "{context}: pointer restored"
            );
            assert_eq!(report.active.unwrap().version, "0.1.0");
        }
        // The drive accepts the update afterwards.
        let report = fixture
            .updater()
            .apply(&UpdateSource::LocalFile(v2), &ApplyOptions::default())
            .unwrap();
        assert_eq!(
            fixture.active_version().as_deref(),
            Some("0.2.0"),
            "{context}"
        );
        assert_eq!(report.to.version, "0.2.0");
        let names = fixture.event_names();
        if outcome == RecoveryOutcome::RolledBack {
            assert!(
                names.contains(&"update.rolled_back"),
                "{context}: {names:?}"
            );
        }
    }
}

#[test]
fn power_loss_during_a_first_install_leaves_nothing_installed_or_the_new_version() {
    for checkpoint in [
        Checkpoint::Staged,
        Checkpoint::JournalSwitching,
        Checkpoint::VersionCommitted,
        Checkpoint::PointerWritten,
        Checkpoint::PointerSwitched,
    ] {
        let fixture = Fixture::new();
        let v1 = fixture.package("v1", &Spec::new("0.1.0"));
        let _ = fixture.updater().apply_with(
            &UpdateSource::LocalFile(v1),
            &ApplyOptions::default(),
            &mut |cp| {
                if cp == checkpoint {
                    Err(Interrupted)
                } else {
                    Ok(())
                }
            },
        );
        fixture.updater().recover().unwrap();
        if checkpoint.after_switch() {
            assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
        } else {
            assert_eq!(fixture.active_version(), None, "{}", checkpoint.as_str());
            assert!(
                fixture
                    .pointer()
                    .is_none_or(|pointer| pointer.get(host()).is_none())
            );
            assert!(fixture.version_dirs().is_empty(), "{}", checkpoint.as_str());
        }
        assert!(fixture.staging_entries().is_empty());
    }
}

#[test]
fn power_loss_at_every_rollback_step_recovers_one_of_the_two_versions() {
    for checkpoint in Checkpoint::ROLLBACK {
        let context = checkpoint.as_str();
        let fixture = Fixture::new();
        fixture.install("0.1.0");
        fixture.install("0.2.0");
        let error = fixture
            .updater()
            .rollback_with(&RollbackOptions::default(), &mut |cp| {
                if cp == checkpoint {
                    tear(&fixture, cp);
                    Err(Interrupted)
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
        assert!(matches!(error, UpdateError::Interrupted(_)), "{context}");
        fixture.updater().recover().unwrap();
        let expected = if checkpoint.after_switch() {
            "0.1.0"
        } else {
            "0.2.0"
        };
        assert_recovered(&fixture, expected, context);
        let entry = fixture.pointer().unwrap().get(host()).cloned().unwrap();
        let other = if expected == "0.1.0" {
            "0.2.0"
        } else {
            "0.1.0"
        };
        assert_eq!(entry.previous.unwrap().version, other, "{context}");
        // Rolling back again works.
        fixture
            .updater()
            .rollback(&RollbackOptions::default())
            .unwrap();
        assert_eq!(
            fixture.active_version().as_deref(),
            Some(other),
            "{context}"
        );
    }
}

#[test]
fn a_launcher_copy_torn_by_power_loss_is_removed_and_blocks_nothing() {
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let v2 = fixture.package("v2", &Spec::new("0.2.0"));
    let launcher = layout::launcher_path(&fixture.paths(), host());
    let mut old_leftover = launcher.clone().into_os_string();
    old_leftover.push(".aidex-new");
    let _ = fixture.updater().apply_with(
        &UpdateSource::LocalFile(v2.clone()),
        &ApplyOptions::default(),
        &mut |cp| {
            if cp == Checkpoint::PointerSwitched {
                fs::write(
                    fixture.root().join("app/staging/upd_torn.launcher"),
                    b"trunc",
                )
                .unwrap();
                fs::write(&old_leftover, b"").unwrap();
                Err(Interrupted)
            } else {
                Ok(())
            }
        },
    );
    let report = fixture.updater().recover().unwrap();
    assert_eq!(report.outcome, RecoveryOutcome::RolledForward);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_recovered(&fixture, "0.2.0", "torn launcher copy");
    assert!(fs::read_to_string(&launcher).unwrap().contains("0.2.0"));

    let report = fixture
        .updater()
        .rollback(&RollbackOptions::default())
        .unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert!(fs::read_to_string(&launcher).unwrap().contains("0.1.0"));
    fixture
        .updater()
        .apply(&UpdateSource::LocalFile(v2), &ApplyOptions::default())
        .unwrap();
    assert!(fs::read_to_string(&launcher).unwrap().contains("0.2.0"));
    assert!(fixture.staging_entries().is_empty());
}

#[test]
fn a_pointer_torn_by_the_filesystem_is_restored_from_the_journal() {
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let before = fixture.pointer_bytes().unwrap();
    let v2 = fixture.package("v2", &Spec::new("0.2.0"));
    let pointer_file = layout::pointer_path(&fixture.paths());
    let _ = fixture.updater().apply_with(
        &UpdateSource::LocalFile(v2),
        &ApplyOptions::default(),
        &mut |cp| {
            if cp == Checkpoint::PointerWritten {
                // A filesystem that does not rename atomically left garbage behind.
                fs::write(&pointer_file, b"{\"schema_version\":1,\"targ").unwrap();
                Err(Interrupted)
            } else {
                Ok(())
            }
        },
    );
    assert_eq!(
        fixture.active_version(),
        None,
        "the launcher refuses the torn pointer"
    );
    let report = fixture.updater().recover().unwrap();
    assert_eq!(report.outcome, RecoveryOutcome::RolledBack);
    assert!(report.restored_pointer);
    assert_eq!(fixture.pointer_bytes().unwrap(), before);
    assert_recovered(&fixture, "0.1.0", "torn pointer");
}

#[test]
fn an_unreadable_journal_is_set_aside_without_touching_the_pointer() {
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let before = fixture.pointer_bytes();
    let journal = journal_path(&fixture.paths());
    fs::write(&journal, b"{\"schema_version\":1,\"id\":").unwrap();
    let report = fixture.updater().recover().unwrap();
    assert_eq!(report.outcome, RecoveryOutcome::JournalSetAside);
    assert!(!journal.exists());
    assert_eq!(fixture.pointer_bytes(), before);
    assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
    let aside = fixture
        .app_files()
        .into_iter()
        .any(|name| name.starts_with("update-journal.json.corrupt-"));
    assert!(aside);
    // A clean drive recovers to `clean`, idempotently.
    assert_eq!(
        fixture.updater().recover().unwrap().outcome,
        RecoveryOutcome::Clean
    );
}

#[test]
fn a_switch_whose_new_version_was_damaged_meanwhile_rolls_back() {
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let v2 = fixture.package("v2", &Spec::new("0.2.0"));
    let _ = fixture.updater().apply_with(
        &UpdateSource::LocalFile(v2),
        &ApplyOptions::default(),
        &mut |cp| {
            if cp == Checkpoint::PointerSwitched {
                Err(Interrupted)
            } else {
                Ok(())
            }
        },
    );
    let target = host();
    fs::write(
        fixture
            .root()
            .join("app/versions")
            .join(format!("0.2.0-{target}"))
            .join(layout::bin_path("aidex", target)),
        "damaged after the switch",
    )
    .unwrap();
    let report = fixture.updater().recover().unwrap();
    assert_eq!(report.outcome, RecoveryOutcome::RolledBack);
    assert_eq!(report.interrupted_state, Some(JournalState::Switching));
    assert_recovered(&fixture, "0.1.0", "damaged new version");
}

#[test]
fn a_version_of_an_unknown_signer_is_left_to_a_program_that_knows_it() {
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let v2 = UpdateSource::LocalFile(fixture.package("v2", &Spec::new("0.2.0")));
    let _ = fixture
        .updater()
        .apply_with(&v2, &ApplyOptions::default(), &mut |checkpoint| {
            if checkpoint == Checkpoint::PointerSwitched {
                Err(Interrupted)
            } else {
                Ok(())
            }
        });
    let before = fixture.tree();
    let keyless = fixture.updater_with(common::config(TrustStore::empty()));
    for _ in 0..2 {
        let error = keyless.recover().unwrap_err();
        assert_eq!(error.reason(), "recovery_untrusted");
        assert!(error.to_string().contains(fixture.key.key_id()), "{error}");
        let mut after = fixture.tree();
        // The record of the program that ended is all that goes.
        after.insert("app/update.lock".into(), before["app/update.lock"].clone());
        assert_eq!(after, before);
    }

    // Neither does a list of revoked keys that cannot be read say anything about it.
    let revoked = revocations_path(&fixture.paths());
    fs::create_dir_all(revoked.parent().unwrap()).unwrap();
    fs::write(&revoked, "{").unwrap();
    fixture.updater().recover().unwrap_err();
    assert_eq!(fixture.pointer_bytes(), before["app/current.json"]);
    assert_eq!(fixture.version_dirs().len(), 2);
    fs::remove_file(&revoked).unwrap();

    // Signed by someone else meanwhile, it is not the version that was accepted.
    let dir = fixture
        .root()
        .join("app/versions")
        .join(format!("0.2.0-{}", host()));
    let signature = fs::read(dir.join(SIGNATURE_FILE_NAME)).unwrap();
    common::sign(&dir, &KeyPair::generate("stranger").unwrap());
    assert_ne!(fs::read(dir.join(SIGNATURE_FILE_NAME)).unwrap(), signature);
    let report = fixture.updater().recover().unwrap();
    assert_eq!(report.outcome, RecoveryOutcome::RolledBack);
    assert_recovered(&fixture, "0.1.0", "signed by someone else");
}

/// A staging folder as a killed installer leaves it, beside entries that only
/// look similar and are not AiDEX's to remove. No two names differ only in case,
/// because macOS and Windows would take them for the same folder.
fn leave_install_staging(fixture: &Fixture) {
    let staging = fixture.root().join("app").join("staging");
    for name in [
        "stage_01J9Z3N5Q7R9T1V3X5Z7B9D1F3",
        "stage_notes",
        "stage_01j9z3n5q7r9t1v3x5z7b9d1f4",
    ] {
        let bundle = staging.join(name).join("bundle");
        fs::create_dir_all(&bundle).unwrap();
        let mut part = fs::File::create(bundle.join("aidex.part")).unwrap();
        part.write_all(b"partial").unwrap();
        // Some file systems only then decide how much a file takes up.
        part.sync_all().unwrap();
    }
}

fn assert_only_unknown_entries_remain(fixture: &Fixture) {
    let mut left = fixture.staging_entries();
    left.sort();
    assert_eq!(left, ["stage_01j9z3n5q7r9t1v3x5z7b9d1f4", "stage_notes"]);
}

#[test]
fn a_killed_installers_staging_folder_is_removed_at_the_next_start() {
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    leave_install_staging(&fixture);
    let report = fixture.updater().recover().unwrap();
    assert_only_unknown_entries_remain(&fixture);
    assert_eq!(report.removed, ["staging/stage_01J9Z3N5Q7R9T1V3X5Z7B9D1F3"]);
}

/// A start or an update beside a running install says so and leaves its files alone.
#[test]
fn nothing_else_touches_a_drive_while_an_install_runs() {
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let v2 = fixture.package("v2", &Spec::new("0.2.0"));
    let source = UpdateSource::LocalFile(v2.clone());
    let options = ApplyOptions::default();
    let policy = SignaturePolicy::require(fixture.trust());
    let mut seen = 0;
    let report = install_signed(
        &InstallSource::Archive(v2),
        fixture.root(),
        &policy,
        &mut |step| {
            if step == InstallStep::Verify {
                let updater = fixture.updater();
                let app = fixture.app_files();
                for error in [
                    updater.recover().unwrap_err(),
                    updater.apply(&source, &options).unwrap_err(),
                    updater.check(&source, &options).unwrap_err(),
                    updater.rollback(&Default::default()).unwrap_err(),
                ] {
                    assert!(
                        matches!(&error, UpdateError::Busy { holder } if holder.starts_with("install stage_")),
                        "{error}"
                    );
                    seen += 1;
                }
                assert_eq!(fixture.staging_entries().len(), 1);
                assert_eq!(fixture.app_files(), app);
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(seen, 4);
    assert_eq!(report.version.as_str(), "0.2.0");
    assert!(fixture.staging_entries().is_empty());
}

#[test]
fn an_update_removes_leftover_staging_whether_it_succeeds_or_fails() {
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let v2 = UpdateSource::LocalFile(fixture.package("v2", &Spec::new("0.2.0")));

    leave_install_staging(&fixture);
    let broken = UpdateSource::LocalFile(fixture.root().join("no-such-package.zip"));
    fixture
        .updater()
        .apply(&broken, &ApplyOptions::default())
        .unwrap_err();
    assert_only_unknown_entries_remain(&fixture);

    leave_install_staging(&fixture);
    fixture
        .updater()
        .apply(&v2, &ApplyOptions::default())
        .unwrap();
    assert_only_unknown_entries_remain(&fixture);
}

/// What a setup program may count as free before it starts the job that recovers.
#[test]
fn the_room_that_recovery_gives_back_is_known_before_it_runs() {
    for checkpoint in Checkpoint::APPLY {
        let context = checkpoint.as_str();
        let fixture = Fixture::new();
        fixture.install("0.1.0");
        assert_eq!(fixture.updater().leftover_bytes(), 0);
        let v2 = fixture.package("v2", &Spec::new("0.2.0").payload(400 * 1024));
        let error = fixture
            .updater()
            .apply_with(
                &UpdateSource::LocalFile(v2),
                &ApplyOptions::default(),
                &mut |reached| {
                    if reached == checkpoint {
                        Err(Interrupted)
                    } else {
                        Ok(())
                    }
                },
            )
            .unwrap_err();
        assert!(matches!(error, UpdateError::Interrupted(_)), "{context}");
        leave_install_staging(&fixture);

        // What is in the two folders that an install fills.
        let filled = || -> u64 {
            ["staging", "versions"]
                .iter()
                .flat_map(|folder| fs::read_dir(fixture.root().join("app").join(folder)).unwrap())
                .map(|entry| occupied_bytes(&entry.unwrap().path()))
                .sum()
        };
        let (tree, before) = (fixture.tree(), filled());
        let left = fixture.updater().leftover_bytes();
        assert_eq!(fixture.tree(), tree, "{context}: asking changes nothing");
        let copied = checkpoint != Checkpoint::JournalStaging && !checkpoint.after_switch();
        assert_eq!(left > 400 * 1024, copied, "{context}: {left}");

        fixture.updater().recover().unwrap();
        assert_eq!(before - filled(), left, "{context}");
        assert_eq!(fixture.updater().leftover_bytes(), 0, "{context}");
    }
}
