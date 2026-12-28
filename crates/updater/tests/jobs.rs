//! Install jobs as a setup program sees them: what they refuse, how they report and stop,
//! and that the drive always has a whole version, however a job ends.

mod common;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    time::Duration,
};

use aidex_bundle::{
    BundleFile, DEV_TRUSTED_KEYS_ENV, FileRole, KeyPair, MANIFEST_FILE_NAME, Revocation,
    RevocationList, SIGNATURE_FILE_NAME, TrustStore, UpdateJournal, journal_path, layout,
    read_manifest, revocations_path,
};
use aidex_updater::{
    CancelToken, Checkpoint, Interrupted, Monitor, Phase, Progress, UpdateAction, UpdateError,
    UpdateSource, Updater,
    jobs::{InstallJob, InstallJobs, JobErrorCode, JobState, KEEP_RECEIPTS},
};
use common::{
    Fixture, Spec, host,
    jobs::{PATIENCE, Stepped, jobs, run},
    raw_archive, sign, write_bundle,
};

fn failure(job: &InstallJob) -> (JobErrorCode, &str) {
    assert_eq!(job.state, JobState::Failed, "{job:?}");
    assert_eq!(job.report, None);
    let error = job.error.as_ref().unwrap();
    assert!(!error.message.is_empty());
    (error.code, &error.reason)
}

fn launcher_name() -> &'static str {
    if host().is_windows() {
        "AiDEX.exe"
    } else {
        "aidex"
    }
}

/// Everything on the drive that decides what runs, and what a job must clean up.
fn installed(fixture: &Fixture) -> (Option<Vec<u8>>, Vec<String>, Vec<String>) {
    (
        fixture.pointer_bytes(),
        fixture.version_dirs(),
        fixture.staging_entries(),
    )
}

#[test]
fn a_job_installs_and_updates_a_signed_package_and_reports_its_bytes() {
    let fixture = Fixture::new();
    let jobs = jobs(&fixture);
    let v1 = Spec::new("0.1.0").payload(600 * 1024);
    let dir = fixture.bundle_dir("v1", &v1, true);
    let bytes = read_manifest(&dir).unwrap().0.total_bytes();
    let first = run(&jobs, &UpdateSource::Directory(dir), fixture.root());
    assert_eq!(first.state, JobState::Completed, "{first:?}");
    assert_eq!(first.error, None);
    assert_eq!(first.phase, Phase::Activate);
    assert_eq!(
        (first.bytes_done, first.bytes_total),
        (bytes * 2, bytes * 2)
    );
    let report = first.report.clone().unwrap();
    assert_eq!(report.action, UpdateAction::Install);
    assert_eq!((&*report.version, &report.previous), ("0.1.0", &None));
    assert_eq!(report.warnings, Vec::<String>::new());
    assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));

    // The names that `packages/client/src/dto/installer.ts` mirrors.
    let json = serde_json::to_value(&first).unwrap();
    assert_eq!(json["state"], "completed");
    assert_eq!(json["phase"], "activate");
    assert_eq!(json["report"]["action"], "install");
    assert_eq!(json["error"], serde_json::Value::Null);
    assert!(json["started_at"].is_string() && json["bytes_total"].is_u64());

    let v2 = fixture.package("v2", &Spec::new("0.2.0").payload(600 * 1024));
    let second = run(&jobs, &UpdateSource::LocalFile(v2), fixture.root());
    let report = second.report.clone().unwrap();
    assert_eq!(report.action, UpdateAction::Upgrade);
    assert_eq!(report.previous.as_deref(), Some("0.1.0"));
    assert_eq!(second.bytes_done, second.bytes_total);
    assert_eq!(fixture.active_version().as_deref(), Some("0.2.0"));
    assert_eq!(fixture.version_dirs().len(), 2, "the way back is kept");

    assert_eq!(jobs.history(fixture.root()).unwrap(), [first, second]);
    assert!(jobs.status("install_unknown").is_none());
    assert!(!jobs.cancel("install_unknown"));
}

#[test]
fn a_new_program_reads_the_history_and_receipts_name_no_folder_of_the_computer() {
    let fixture = Fixture::new();
    let folder = fixture
        .root()
        .join(".aidex")
        .join("runtime")
        .join("install-jobs");
    assert_eq!(jobs(&fixture).history(fixture.root()).unwrap(), []);
    assert!(!folder.exists(), "reading changes nothing");

    let missing = UpdateSource::LocalFile(fixture.out.path().join("missing.zip"));
    let failed = run(&jobs(&fixture), &missing, fixture.root());
    assert_eq!(
        failure(&failed),
        (JobErrorCode::NoPackage, "source_not_found")
    );
    let detail = failed.error.as_ref().unwrap().detail.clone().unwrap();
    assert!(detail.contains("missing.zip"), "{detail}");
    let v1 = UpdateSource::Directory(fixture.bundle_dir("v1", &Spec::new("0.1.0"), true));
    run(&jobs(&fixture), &v1, fixture.root());

    for name in ["install_damaged.json", "install_large.json"] {
        let size = if name.contains("large") { 1 << 20 } else { 3 };
        fs::write(folder.join(name), vec![b'{'; size]).unwrap();
    }
    let history = jobs(&fixture).history(fixture.root()).unwrap();
    let states: Vec<JobState> = history.iter().map(|job| job.state).collect();
    assert_eq!(states, [JobState::Failed, JobState::Completed]);
    let error = history[0].error.as_ref().unwrap();
    assert_eq!(error.code, JobErrorCode::NoPackage);
    assert_eq!(error.detail, None);
    let out = fixture.out.path().to_string_lossy().replace('\\', "\\\\");
    let root = fixture.root().to_string_lossy().replace('\\', "\\\\");
    for job in &history {
        let receipt = fs::read_to_string(folder.join(format!("{}.json", job.id))).unwrap();
        assert!(
            !receipt.contains(&*out) && !receipt.contains(&*root),
            "{receipt}"
        );
    }
}

#[test]
fn a_drive_keeps_the_newest_receipts_only() {
    let fixture = Fixture::new();
    let missing = UpdateSource::LocalFile(fixture.out.path().join("missing.zip"));
    let first = run(&jobs(&fixture), &missing, fixture.root());
    let folder = fixture.root().join(".aidex/runtime/install-jobs");
    let receipt = fs::read_to_string(folder.join(format!("{}.json", first.id))).unwrap();
    let year = |year: usize| format!("{year}-01-01T00:00:00.000Z");
    assert!(receipt.contains(first.started_at.as_str()), "{receipt}");
    for index in 0..KEEP_RECEIPTS {
        let old = receipt
            .replace(&first.id, &format!("install_old{index}"))
            .replace(first.started_at.as_str(), &year(2000 + index));
        fs::write(folder.join(format!("install_old{index}.json")), old).unwrap();
    }
    fs::write(folder.join("install_damaged.json"), "{").unwrap();
    fs::write(folder.join("notes.txt"), "not a receipt").unwrap();

    let last = run(&jobs(&fixture), &missing, fixture.root());
    let history = jobs(&fixture).history(fixture.root()).unwrap();
    assert_eq!(history.len(), KEEP_RECEIPTS);
    let ids: Vec<&str> = history.iter().map(|job| &*job.id).collect();
    assert_eq!(ids[KEEP_RECEIPTS - 2..], [&*first.id, &*last.id]);
    assert_eq!(ids[0], "install_old2", "the oldest two are gone");
    assert!(!folder.join("install_damaged.json").exists());
    assert!(folder.join("notes.txt").exists());
}

/// A package the job must refuse, by name.
type Bad = (&'static str, UpdateSource, JobErrorCode, &'static str);

/// Packages that were not signed, not signed by us, or changed after signing.
fn untrusted_packages(fixture: &Fixture) -> Vec<Bad> {
    let spec = Spec::new("0.2.0");
    let stranger = KeyPair::generate("stranger").unwrap();
    let cli = layout::bin_path(layout::CLI_BINARY, host());
    let library = "bin/injected.dll";
    let edit_manifest = |dir: &Path| {
        let (mut manifest, _) = read_manifest(dir).unwrap();
        manifest.rustc = Some("rustc of someone else".into());
        fs::write(dir.join(MANIFEST_FILE_NAME), manifest.to_json().unwrap()).unwrap();
    };
    type Change<'a> = &'a dyn Fn(&Path);
    let changes: [(&str, Change<'_>, JobErrorCode, &str); 9] = [
        (
            "unsigned",
            &|dir| fs::remove_file(dir.join(SIGNATURE_FILE_NAME)).unwrap(),
            JobErrorCode::NotSigned,
            "unsigned",
        ),
        (
            "stranger",
            &|dir| sign(dir, &stranger),
            JobErrorCode::UntrustedKey,
            "unknown_key",
        ),
        (
            "changed-manifest",
            &edit_manifest,
            JobErrorCode::Damaged,
            "signature_manifest_mismatch",
        ),
        (
            "forged",
            &|dir| {
                // A signature of ours over something else, passed off as one over this.
                edit_manifest(dir);
                let path = dir.join(SIGNATURE_FILE_NAME);
                let mut signature: serde_json::Value =
                    serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
                signature["manifest_sha256"] = read_manifest(dir).unwrap().1.into();
                fs::write(path, signature.to_string()).unwrap();
            },
            JobErrorCode::Damaged,
            "bad_signature",
        ),
        (
            "garbled-signature",
            &|dir| fs::write(dir.join(SIGNATURE_FILE_NAME), "{").unwrap(),
            JobErrorCode::Damaged,
            "malformed_signature",
        ),
        (
            "changed-program",
            &|dir| {
                let path = dir.join(&cli);
                let mut program = fs::read(&path).unwrap();
                program[0] ^= 1;
                fs::write(path, program).unwrap();
            },
            JobErrorCode::Damaged,
            "tampered",
        ),
        (
            "missing-program",
            &|dir| fs::remove_file(dir.join(&cli)).unwrap(),
            JobErrorCode::Damaged,
            "missing_critical_file",
        ),
        (
            "listed-injection",
            &|dir| {
                let page = "docs/injected.html";
                fs::write(dir.join(page), "injected").unwrap();
                let (mut manifest, _) = read_manifest(dir).unwrap();
                let file = BundleFile::describe(dir, page, FileRole::Doc, false);
                manifest.files.push(file.unwrap());
                manifest.normalize();
                fs::write(dir.join(MANIFEST_FILE_NAME), manifest.to_json().unwrap()).unwrap();
            },
            JobErrorCode::Damaged,
            "signature_manifest_mismatch",
        ),
        (
            "unlisted-injection",
            &|dir| fs::write(dir.join(library), "injected").unwrap(),
            JobErrorCode::Damaged,
            "tampered",
        ),
    ];
    let mut packages = Vec::new();
    for (name, change, code, reason) in changes {
        let dir = fixture.bundle_dir(name, &spec, true);
        change(&dir);
        let archive = fixture.out.path().join(format!("{name}.zip"));
        raw_archive(&dir, "aidex-0.2.0", &archive);
        packages.push((name, UpdateSource::LocalFile(archive), code, reason));
        let reason = match name {
            // Only what the manifest lists is copied, so this never reaches the drive.
            "unlisted-injection" => continue,
            "missing-program" => "tampered",
            _ => reason,
        };
        packages.push((name, UpdateSource::Directory(dir), code, reason));
    }
    packages
}

#[test]
fn unsigned_wrongly_signed_and_tampered_packages_are_refused() {
    for first_install in [true, false] {
        let fixture = Fixture::new();
        if !first_install {
            fixture.install("0.1.0");
        }
        let before = installed(&fixture);
        let jobs = jobs(&fixture);
        for (name, source, code, reason) in untrusted_packages(&fixture) {
            let job = run(&jobs, &source, fixture.root());
            assert_eq!(failure(&job), (code, reason), "{name} {source:?}: {job:?}");
            assert_eq!(installed(&fixture), before, "{name}");
        }
        let expected = (!first_install).then_some("0.1.0");
        assert_eq!(fixture.active_version().as_deref(), expected);
    }
}

#[test]
fn a_revoked_key_and_a_build_without_a_release_key_install_nothing() {
    let fixture = Fixture::new();
    let source = UpdateSource::Directory(fixture.bundle_dir("v1", &Spec::new("0.1.0"), true));

    let keyless = InstallJobs::new(common::config(TrustStore::empty()));
    let job = run(&keyless, &source, fixture.root());
    assert_eq!(
        failure(&job),
        (JobErrorCode::UntrustedKey, "no_trusted_key")
    );
    let message = &job.error.as_ref().unwrap().message;
    assert!(message.contains("no release key"), "{message}");
    assert!(!fixture.root().join("app/update-journal.json").exists());

    let paths = fixture.paths();
    let mut list = RevocationList::default();
    list.add(Revocation {
        key_id: fixture.key.key_id().into(),
        reason: Some("lost".into()),
        revoked_at: None,
    });
    list.store(&revocations_path(&paths)).unwrap();
    let job = run(&jobs(&fixture), &source, fixture.root());
    assert_eq!(failure(&job), (JobErrorCode::UntrustedKey, "revoked_key"));
    assert_eq!(installed(&fixture), (None, vec![], vec![]));
}

/// What a listed file is in the package folder instead, given its place and its content.
type Odd = (&'static str, fn(&Path, &[u8]));

#[test]
fn a_package_folder_with_a_listed_file_that_is_too_large_or_no_file_is_damaged() {
    let odd: &[Odd] = &[
        ("too large", |at, content| {
            fs::write(at, content).unwrap();
            let file = fs::File::options().write(true).open(at).unwrap();
            file.set_len(64 << 20).unwrap();
        }),
        ("a folder", |at, _| fs::create_dir(at).unwrap()),
        #[cfg(unix)]
        ("a pipe", |at, _| {
            let made = Command::new("mkfifo").arg(at).status().unwrap();
            assert!(made.success());
        }),
        #[cfg(unix)]
        ("a link", |at, content| {
            let elsewhere = at.with_extension("elsewhere");
            fs::write(&elsewhere, content).unwrap();
            std::os::unix::fs::symlink(elsewhere, at).unwrap();
        }),
    ];
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let before = installed(&fixture);
    let jobs = jobs(&fixture);
    for (name, put) in odd {
        let dir = fixture.bundle_dir(&name.replace(' ', "-"), &Spec::new("0.2.0"), true);
        let last = dir.join(&read_manifest(&dir).unwrap().0.files.last().unwrap().path);
        let content = fs::read(&last).unwrap();
        fs::remove_file(&last).unwrap();
        put(&last, &content);
        let job = run(&jobs, &UpdateSource::Directory(dir), fixture.root());
        assert_eq!(failure(&job), (JobErrorCode::Damaged, "tampered"), "{name}");
        assert_eq!((job.phase, job.bytes_done), (Phase::Copy, 0), "{name}");
        assert_eq!(installed(&fixture), before, "{name}");
    }
    assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
}

/// All that is on the drive but receipts, the lock and the record of who has it.
fn contents(fixture: &Fixture) -> BTreeMap<String, Option<Vec<u8>>> {
    let mut tree = fixture.tree();
    tree.retain(|path, _| !path.starts_with(".aidex/runtime") && path != "app/update.lock");
    tree
}

/// A first install of `source` whose program ends at `checkpoint`.
fn interrupt_at(fixture: &Fixture, source: &UpdateSource, checkpoint: Checkpoint) {
    let faulty = jobs(fixture).with_faults(move |reached| {
        if reached == checkpoint {
            Err(Interrupted)
        } else {
            Ok(())
        }
    });
    let job = run(&faulty, source, fixture.root());
    assert_eq!(job.state, JobState::Interrupted, "{job:?}");
}

#[test]
fn a_build_without_a_release_key_leaves_an_interrupted_install_as_it_is() {
    for checkpoint in Checkpoint::APPLY {
        let context = checkpoint.as_str();
        let fixture = Fixture::new();
        let source = UpdateSource::Directory(fixture.bundle_dir("v1", &Spec::new("0.1.0"), true));
        interrupt_at(&fixture, &source, checkpoint);
        let before = contents(&fixture);

        let keyless = InstallJobs::new(common::config(TrustStore::empty()));
        let job = run(&keyless, &source, fixture.root());
        assert_eq!(
            failure(&job),
            (JobErrorCode::UntrustedKey, "no_trusted_key"),
            "{context}"
        );
        assert_eq!(contents(&fixture), before, "{context}");

        let again = run(&jobs(&fixture), &source, fixture.root());
        assert_eq!(again.state, JobState::Completed, "{context}: {again:?}");
        assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
    }
}

/// Setup of another publisher, which trusts its own key only.
#[test]
fn a_job_does_not_undo_an_active_version_whose_signer_it_does_not_know() {
    for checkpoint in Checkpoint::APPLY {
        let context = checkpoint.as_str();
        let fixture = Fixture::new();
        let ours = UpdateSource::Directory(fixture.bundle_dir("v1", &Spec::new("0.1.0"), true));
        interrupt_at(&fixture, &ours, checkpoint);
        let before = contents(&fixture);

        let other = Fixture::new();
        let theirs = UpdateSource::Directory(other.bundle_dir("v2", &Spec::new("0.2.0"), true));
        let job = run(&jobs(&other), &theirs, fixture.root());
        let unfinished = [Checkpoint::PointerSwitched, Checkpoint::LaunchersPlaced];
        if !unfinished.contains(&checkpoint) {
            // Nothing that anyone may still need is in the way.
            assert_eq!(job.state, JobState::Completed, "{context}: {job:?}");
            continue;
        }
        assert_eq!(
            failure(&job),
            (JobErrorCode::UntrustedKey, "recovery_untrusted"),
            "{context}"
        );
        let message = &job.error.as_ref().unwrap().message;
        assert!(message.contains("did not finish"), "{message}");
        assert_eq!(contents(&fixture), before, "{context}");
        assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));

        let again = run(&jobs(&fixture), &ours, fixture.root());
        assert_eq!(again.state, JobState::Completed, "{context}: {again:?}");
        assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
    }
}

#[test]
fn a_package_folder_that_is_gone_or_has_a_link_for_a_manifest_is_named() {
    let fixture = Fixture::new();
    let dir = fixture.bundle_dir("v1", &Spec::new("0.1.0"), true);
    let source = UpdateSource::Directory(dir.clone());
    // After the job found it, and before it looked into it.
    let faulty = jobs(&fixture).with_faults(move |reached| {
        if reached == Checkpoint::JournalStaging {
            fs::remove_dir_all(&dir).unwrap();
        }
        Ok(())
    });
    let job = run(&faulty, &source, fixture.root());
    assert_eq!(failure(&job), (JobErrorCode::NoPackage, "source_not_found"));

    #[cfg(unix)]
    {
        let dir = fixture.bundle_dir("linked", &Spec::new("0.1.0"), true);
        let elsewhere = fixture.out.path().join("manifest");
        fs::rename(dir.join(MANIFEST_FILE_NAME), &elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, dir.join(MANIFEST_FILE_NAME)).unwrap();
        let linked = UpdateSource::Directory(dir);
        let job = run(&jobs(&fixture), &linked, fixture.root());
        assert_eq!(failure(&job), (JobErrorCode::Damaged, "tampered"));
    }
    assert_eq!(installed(&fixture), (None, vec![], vec![]));
}

#[test]
fn the_version_that_is_there_decides_what_a_job_does() {
    let fixture = Fixture::new();
    let jobs = jobs(&fixture);
    let old = UpdateSource::LocalFile(fixture.package("old", &Spec::new("0.1.0")));
    let new = UpdateSource::LocalFile(fixture.install("0.2.0"));
    let other = Spec::new("0.2.0").tag("other");
    let other = UpdateSource::LocalFile(fixture.package("other", &other));
    let before = installed(&fixture);
    assert_eq!(
        failure(&run(&jobs, &old, fixture.root())),
        (JobErrorCode::NotNewer, "downgrade")
    );
    assert_eq!(
        failure(&run(&jobs, &other, fixture.root())),
        (JobErrorCode::NotNewer, "not_newer")
    );
    assert_eq!(installed(&fixture), before);

    // Installing the same version again brings back a launcher that was lost.
    let launcher = fixture.root().join(launcher_name());
    let content = fs::read(&launcher).unwrap();
    fs::remove_file(&launcher).unwrap();
    let job = run(&jobs, &new, fixture.root());
    assert_eq!(job.state, JobState::Completed, "{job:?}");
    assert_eq!(job.report.unwrap().action, UpdateAction::UpToDate);
    assert_eq!(job.bytes_done, job.bytes_total);
    assert_eq!(fs::read(&launcher).unwrap(), content);
    assert_eq!(installed(&fixture), before);

    // And repairs a damaged one.
    let dir = fixture.version_dirs().remove(0);
    let versions = fixture.root().join("app/versions");
    let cli = layout::bin_path(layout::CLI_BINARY, host());
    fs::write(versions.join(dir).join(cli), "damaged").unwrap();
    assert_eq!(fixture.active_version(), None);
    let job = run(&jobs, &new, fixture.root());
    let report = job.report.unwrap();
    assert_eq!(
        (report.action, report.previous),
        (UpdateAction::Repair, None)
    );
    assert!(!job.damaged);
    assert_eq!(fixture.active_version().as_deref(), Some("0.2.0"));
}

#[test]
fn a_damaged_version_is_known_as_such_until_it_is_replaced() {
    let fixture = Fixture::new();
    let package = UpdateSource::LocalFile(fixture.package("v1", &Spec::new("0.1.0")));
    assert!(!run(&jobs(&fixture), &package, fixture.root()).damaged);
    let version = fixture.version_dirs().remove(0);
    let version = fixture.root().join("app/versions").join(version);
    fs::write(version.join(SIGNATURE_FILE_NAME), "damaged").unwrap();
    let before = installed(&fixture);

    // The next program knows what a cancelled repair left, from the receipt.
    let stepped = Stepped::new(&fixture);
    let id = stepped
        .jobs
        .start(package.clone(), fixture.root())
        .unwrap()
        .id;
    stepped.until(Checkpoint::Staged);
    assert!(stepped.jobs.cancel(&id));
    let cancelled = stepped.finish(&id);
    assert_eq!(cancelled.state, JobState::Cancelled, "{cancelled:?}");
    assert!(cancelled.damaged);
    assert_eq!(installed(&fixture), before);
    let history = jobs(&fixture).history(fixture.root()).unwrap();
    let damaged: Vec<bool> = history.iter().map(|job| job.damaged).collect();
    assert_eq!(damaged, [false, true]);

    let mut seen: Vec<(Phase, bool)> = Vec::new();
    follow(&fixture.updater(), &package, &mut |_, progress, _| {
        seen.push((progress.phase, progress.damaged));
    })
    .unwrap();
    seen.dedup();
    assert_eq!(
        seen,
        [
            (Phase::Check, false),
            (Phase::Check, true),
            (Phase::Copy, true),
            (Phase::Verify, true),
            (Phase::Test, true),
            (Phase::Activate, true),
            (Phase::Activate, false),
        ]
    );
}

#[test]
fn a_file_of_someone_else_in_the_place_of_the_launcher_is_left_alone() {
    let fixture = Fixture::new();
    let launcher = fixture.root().join(launcher_name());
    fs::write(&launcher, "mine").unwrap();
    let source = UpdateSource::Directory(fixture.bundle_dir("v1", &Spec::new("0.1.0"), true));
    let job = run(&jobs(&fixture), &source, fixture.root());
    assert_eq!(failure(&job), (JobErrorCode::Occupied, "occupied"));
    assert_eq!(fs::read_to_string(&launcher).unwrap(), "mine");
    assert_eq!(installed(&fixture), (None, vec![], vec![]));
}

#[test]
fn a_job_does_not_claim_success_without_a_launcher() {
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let v2 = UpdateSource::LocalFile(fixture.package("v2", &Spec::new("0.2.0")));
    let launcher = fixture.root().join(launcher_name());
    let faulty = jobs(&fixture).with_faults({
        let launcher = launcher.clone();
        move |checkpoint| {
            if checkpoint == Checkpoint::PointerSwitched {
                fs::remove_file(&launcher).unwrap();
                fs::create_dir(&launcher).unwrap();
            }
            Ok(())
        }
    });
    let job = run(&faulty, &v2, fixture.root());
    assert_eq!(failure(&job), (JobErrorCode::Failed, "launcher_missing"));
    fs::remove_dir(&launcher).unwrap();
    let job = run(&jobs(&fixture), &v2, fixture.root());
    assert_eq!(job.state, JobState::Completed, "{job:?}");
    assert!(aidex_bundle::is_aidex_launcher(&launcher).unwrap());
}

#[test]
fn a_job_can_be_cancelled_until_its_version_is_being_activated() {
    for checkpoint in Checkpoint::APPLY {
        let context = checkpoint.as_str();
        let fixture = Fixture::new();
        fixture.install("0.1.0");
        let before = installed(&fixture);
        let v2 = UpdateSource::LocalFile(fixture.package("v2", &Spec::new("0.2.0")));
        let stepped = Stepped::new(&fixture);
        let id = stepped.jobs.start(v2.clone(), fixture.root()).unwrap().id;
        stepped.until(checkpoint);
        let activating = Checkpoint::APPLY[5..].contains(&checkpoint);
        assert_eq!(stepped.jobs.cancel(&id), !activating, "{context}");
        let jobs = stepped.jobs.clone();
        let ended = stepped.finish(&id);
        assert!(!jobs.cancel(&id), "it is over");
        if activating {
            assert_eq!(ended.state, JobState::Completed, "{context}: {ended:?}");
            assert_eq!(fixture.active_version().as_deref(), Some("0.2.0"));
            continue;
        }
        assert_eq!(ended.state, JobState::Cancelled, "{context}: {ended:?}");
        assert_eq!((&ended.report, &ended.error), (&None, &None));
        assert_eq!(installed(&fixture), before, "{context}");
        assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
        assert_eq!(fixture.app_files().len(), 2, "{context}: no lock is left");
        let history = self::jobs(&fixture).history(fixture.root()).unwrap();
        assert_eq!(history.last().unwrap().state, JobState::Cancelled);

        let again = run(&self::jobs(&fixture), &v2, fixture.root());
        assert_eq!(again.state, JobState::Completed, "{context}: {again:?}");
    }
}

/// Start a job and cancel it at once. The job if that was in time.
fn cancel_at_once(jobs: &InstallJobs, source: &UpdateSource, root: &Path) -> Option<InstallJob> {
    let id = jobs.start(source.clone(), root).unwrap().id;
    let in_time = jobs.cancel(&id);
    let ended = jobs.wait(&id, PATIENCE).unwrap();
    assert_eq!(ended.state == JobState::Cancelled, in_time, "{ended:?}");
    in_time.then_some(ended)
}

#[test]
fn a_job_cancelled_while_another_program_has_the_drive_ends_as_cancelled() {
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let v2 = UpdateSource::LocalFile(fixture.package("v2", &Spec::new("0.2.0")));
    let other = Stepped::new(&fixture);
    let id = other.jobs.start(v2.clone(), fixture.root()).unwrap().id;
    other.until(Checkpoint::Staged);
    let jobs = jobs(&fixture);
    // A job finds a busy drive quickly, so the cancel may be too late a few times.
    let ended = (0..1000)
        .find_map(|_| cancel_at_once(&jobs, &v2, fixture.root()))
        .unwrap();
    assert_eq!((&ended.report, &ended.error), (&None, &None));
    // Jobs that start in the same millisecond have no fixed order.
    let history = self::jobs(&fixture).history(fixture.root()).unwrap();
    let saved = history.iter().find(|job| job.id == ended.id).unwrap();
    assert_eq!(saved.state, JobState::Cancelled);
    assert_eq!(other.finish(&id).state, JobState::Completed);
    assert_eq!(fixture.active_version().as_deref(), Some("0.2.0"));
}

#[test]
fn a_job_cancelled_while_it_finishes_an_interrupted_install_ends_as_cancelled() {
    let fixture = Fixture::new();
    // Reading it takes a while.
    let spec = Spec::new("0.2.0").payload(8 << 20);
    let v2 = UpdateSource::Directory(fixture.bundle_dir("v2", &spec, true));
    let v3 = UpdateSource::LocalFile(fixture.package("v3", &Spec::new("0.3.0")));
    let unfinished = || {
        let journal = UpdateJournal::load(&journal_path(&fixture.paths())).unwrap();
        !journal.unwrap().state.is_terminal()
    };
    let stopped_in_recovery = (0..20).any(|_| {
        for path in ["app/current.json", "app/update-journal.json"] {
            let _ = fs::remove_file(fixture.root().join(path));
        }
        let _ = fs::remove_dir_all(fixture.root().join("app/versions"));
        interrupt_at(&fixture, &v2, Checkpoint::PointerSwitched);
        assert!(unfinished());
        let Some(ended) = cancel_at_once(&jobs(&fixture), &v3, fixture.root()) else {
            return false;
        };
        assert_eq!((&ended.report, &ended.error), (&None, &None));
        // Whether recovery got to its end or not, the version that it found is whole.
        assert_eq!(fixture.active_version().as_deref(), Some("0.2.0"));
        unfinished()
    });
    assert!(stopped_in_recovery, "reading a version did not stop");

    let job = run(&jobs(&fixture), &v3, fixture.root());
    assert_eq!(job.state, JobState::Completed, "{job:?}");
    assert_eq!(fixture.active_version().as_deref(), Some("0.3.0"));
    assert_eq!(fixture.version_dirs().len(), 2);
}

/// Follow an apply with `follow`, which gets the number of the report, and may cancel.
fn follow(
    updater: &Updater,
    source: &UpdateSource,
    follow: &mut dyn FnMut(usize, Progress, &CancelToken),
) -> Result<(), UpdateError> {
    let cancel = CancelToken::new();
    let mut reports = 0;
    updater
        .apply_monitored(
            source,
            &Default::default(),
            Monitor {
                cancel: &cancel,
                progress: &mut |progress| {
                    follow(reports, progress, &cancel);
                    reports += 1;
                },
                checkpoint: &mut |_| Ok(()),
            },
        )
        .map(drop)
}

#[test]
fn every_block_is_reported_and_a_cancel_stops_at_the_next_one() {
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let before = installed(&fixture);
    let spec = Spec::new("0.2.0").payload(700 * 1024);
    let dir = fixture.bundle_dir("dir", &spec, true);
    let sources = [
        UpdateSource::Directory(dir),
        UpdateSource::LocalFile(fixture.package("archive", &spec)),
    ];
    for source in &sources {
        let drive = Fixture::new();
        let updater = drive.updater_with(common::config(fixture.trust()));
        let mut seen: Vec<Progress> = Vec::new();
        follow(&updater, source, &mut |_, progress, _| seen.push(progress)).unwrap();
        let phases: Vec<Phase> = {
            let mut phases: Vec<Phase> = seen.iter().map(|progress| progress.phase).collect();
            phases.dedup();
            phases
        };
        assert_eq!(
            phases,
            [
                Phase::Check,
                Phase::Copy,
                Phase::Verify,
                Phase::Test,
                Phase::Activate
            ]
        );
        assert!(seen.is_sorted_by_key(|progress| progress.bytes_done));
        let total = seen[0].bytes_total;
        assert!(total > 2 * 700 * 1024);
        assert!(seen.iter().all(|progress| progress.bytes_total == total));
        assert_eq!(seen.last().unwrap().bytes_done, total);
        let inside = |phase| {
            let reports = seen.iter().filter(|progress| progress.phase == phase);
            let steps: BTreeSet<u64> = reports.map(|progress| progress.bytes_done).collect();
            steps.len()
        };
        assert!(inside(Phase::Copy) > 3 && inside(Phase::Verify) > 3);

        for stop in 0..seen.len() - 1 {
            let mut last = 0;
            let error = follow(&fixture.updater(), source, &mut |report, _, cancel| {
                last = report;
                if report == stop {
                    assert!(cancel.cancel());
                }
            })
            .unwrap_err();
            assert!(matches!(error, UpdateError::Cancelled), "{stop}: {error}");
            assert_eq!(last, stop, "nothing is done after the cancel");
            assert_eq!(installed(&fixture), before, "{stop}");
        }
    }
    assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
}

/// Nothing is copied while the version that is there is compared with the package.
#[test]
fn comparing_the_installed_version_can_be_stopped_and_writes_nothing() {
    let fixture = Fixture::new();
    let spec = Spec::new("0.1.0").payload(700 * 1024);
    let package = UpdateSource::LocalFile(fixture.package("v1", &spec));
    follow(&fixture.updater(), &package, &mut |_, _, _| {}).unwrap();
    let before = (fixture.pointer_bytes(), fixture.version_dirs());

    let mut reports = 0;
    follow(&fixture.updater(), &package, &mut |_, progress, _| {
        assert_eq!(progress.phase, Phase::Check);
        reports += 1;
    })
    .unwrap();
    assert!(reports > 4, "{reports}");
    for stop in 0..reports {
        let error = follow(&fixture.updater(), &package, &mut |report, _, cancel| {
            assert!(report <= stop, "nothing is done after the cancel");
            if report == stop {
                assert!(cancel.cancel());
            }
        })
        .unwrap_err();
        assert!(matches!(error, UpdateError::Cancelled), "{stop}: {error}");
    }

    // Without its manifest, the folder is what an unplugged drive leaves.
    let manifest = fixture.root().join(aidex_drive::MANIFEST_FILE_NAME);
    let content = fs::read(&manifest).unwrap();
    let mut unplugged = Default::default();
    let error = follow(&fixture.updater(), &package, &mut |report, _, _| {
        if report == 3 {
            fs::remove_file(&manifest).unwrap();
            unplugged = fixture.tree();
        }
    })
    .unwrap_err();
    assert!(matches!(error, UpdateError::DriveRemoved), "{error}");
    assert_eq!(fixture.tree(), unplugged);
    fs::write(&manifest, content).unwrap();
    assert_eq!((fixture.pointer_bytes(), fixture.version_dirs()), before);
}

#[test]
fn a_package_that_is_exchanged_after_it_was_accepted_is_refused() {
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let before = installed(&fixture);
    let accepted = fixture.bundle_dir("accepted", &Spec::new("0.2.0"), true);
    let other = fixture.bundle_dir("other", &Spec::new("0.3.0"), true);
    let faulty = {
        let accepted = accepted.clone();
        jobs(&fixture).with_faults(move |reached| {
            if reached == Checkpoint::JournalStaging {
                fs::remove_dir_all(&accepted).unwrap();
                fs::rename(&other, &accepted).unwrap();
            }
            Ok(())
        })
    };
    let source = UpdateSource::Directory(accepted);
    let job = run(&faulty, &source, fixture.root());
    assert_eq!(failure(&job), (JobErrorCode::Damaged, "tampered"));
    assert_eq!(installed(&fixture), before);
    assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
}

#[test]
fn one_job_runs_on_a_drive_and_another_drive_is_not_affected() {
    let fixture = Fixture::new();
    let v1 = UpdateSource::Directory(fixture.bundle_dir("v1", &Spec::new("0.1.0"), true));
    let stepped = Stepped::new(&fixture);
    let id = stepped.jobs.start(v1.clone(), fixture.root()).unwrap().id;
    stepped.until(Checkpoint::Staged);

    let error = stepped.jobs.start(v1.clone(), fixture.root()).unwrap_err();
    assert_eq!((error.code, &*error.reason), (JobErrorCode::Busy, "busy"));
    let still = stepped.jobs.wait(&id, Duration::ZERO).unwrap();
    assert_eq!(still.state, JobState::Running);
    assert!(still.bytes_done > 0);
    // Another part of the program, or another program, does not know the job.
    let other = run(&jobs(&fixture), &v1, fixture.root());
    assert_eq!(failure(&other), (JobErrorCode::Busy, "busy"));

    let elsewhere = Fixture::new();
    let same_key = InstallJobs::new(common::config(fixture.trust()));
    let job = run(&same_key, &v1, elsewhere.root());
    assert_eq!(job.state, JobState::Completed);

    assert_eq!(stepped.finish(&id).state, JobState::Completed);
    assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
}

#[test]
fn a_job_ends_even_if_its_program_makes_a_mistake() {
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let v2 = UpdateSource::LocalFile(fixture.package("v2", &Spec::new("0.2.0")));
    let faulty = jobs(&fixture).with_faults(|checkpoint| {
        assert_ne!(checkpoint, Checkpoint::Staged, "a mistake for this test");
        Ok(())
    });
    let job = run(&faulty, &v2, fixture.root());
    assert_eq!(failure(&job), (JobErrorCode::Failed, "io"));
    assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
    // The program goes on, so its next job continues.
    let job = run(&jobs(&fixture), &v2, fixture.root());
    assert_eq!(job.state, JobState::Completed, "{job:?}");
    assert!(fixture.staging_entries().is_empty());
}

const KILLED_DRIVE: &str = "AIDEX_TEST_KILLED_DRIVE";
const KILLED_SOURCE: &str = "AIDEX_TEST_KILLED_SOURCE";
const KILLED_AT: &str = "AIDEX_TEST_KILLED_AT";

/// Not a test of its own: the program that
/// `a_program_killed_at_any_step_leaves_a_whole_version` starts and kills.
#[test]
fn install_until_killed() {
    let (Some(drive), Some(source), Ok(at)) = (
        std::env::var_os(KILLED_DRIVE).map(PathBuf::from),
        std::env::var_os(KILLED_SOURCE).map(PathBuf::from),
        std::env::var(KILLED_AT),
    ) else {
        return;
    };
    let config = common::config(TrustStore::builtin().unwrap());
    let jobs = InstallJobs::new(config).with_faults(move |checkpoint| {
        if checkpoint.as_str() == at {
            println!("reached {at}");
            std::io::stdout().flush().unwrap();
            loop {
                std::thread::park();
            }
        }
        Ok(())
    });
    let id = jobs
        .start(UpdateSource::LocalFile(source), &drive)
        .unwrap()
        .id;
    // Longer than the other side waits; a run that is not killed ends here.
    let ended = jobs.wait(&id, PATIENCE * 2).unwrap();
    println!("ended {ended:?}");
}

/// A program with a job that waits at `checkpoint`.
fn program_at(fixture: &Fixture, source: &Path, checkpoint: Checkpoint) -> Child {
    let trusted = format!("updater-tests={}", fixture.key.public_key_hex());
    let mut program = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "install_until_killed", "--nocapture"])
        .env(DEV_TRUSTED_KEYS_ENV, trusted)
        .env(KILLED_DRIVE, fixture.root())
        .env(KILLED_SOURCE, source)
        .env(KILLED_AT, checkpoint.as_str())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(program.stdout.take().unwrap());
    let mut seen = String::new();
    while !seen.contains("reached ") {
        if output.read_line(&mut seen).unwrap() == 0 {
            let _ = program.kill();
            let _ = program.wait();
            panic!("{}: the program ended\n{seen}", checkpoint.as_str());
        }
    }
    program
}

#[test]
fn a_program_killed_at_any_step_leaves_a_whole_version() {
    for checkpoint in Checkpoint::APPLY {
        let context = checkpoint.as_str();
        let fixture = Fixture::new();
        fixture.install("0.1.0");
        let package = fixture.package("v2", &Spec::new("0.2.0"));
        let v2 = UpdateSource::LocalFile(package.clone());
        let mut program = program_at(&fixture, &package, checkpoint);

        // While it lives, nobody else works on the drive.
        let busy = run(&jobs(&fixture), &v2, fixture.root());
        assert_eq!(failure(&busy), (JobErrorCode::Busy, "busy"), "{context}");
        program.kill().unwrap();
        program.wait().unwrap();

        // The launcher finds a whole version at once.
        let expected = if checkpoint.after_switch() {
            "0.2.0"
        } else {
            "0.1.0"
        };
        assert_eq!(
            fixture.active_version().as_deref(),
            Some(expected),
            "{context}"
        );
        let history = jobs(&fixture).history(fixture.root()).unwrap();
        assert_eq!(history[0].state, JobState::Interrupted, "{context}");

        // Setup starts again, or AiDEX does first.
        if checkpoint.as_str().len() % 2 == 0 {
            fixture.updater().recover().unwrap();
            assert_eq!(fixture.active_version().as_deref(), Some(expected));
        }
        let again = run(&jobs(&fixture), &v2, fixture.root());
        assert_eq!(again.state, JobState::Completed, "{context}: {again:?}");
        assert_eq!(fixture.active_version().as_deref(), Some("0.2.0"));
        assert_eq!(fixture.version_dirs().len(), 2, "{context}");
        assert!(fixture.staging_entries().is_empty(), "{context}");
        assert_eq!(
            fixture.app_files(),
            ["current.json", "update-journal.json"],
            "{context}"
        );
    }
}

/// The same for the very first install, where the old version is none.
#[test]
fn an_interrupted_first_install_leaves_nothing_or_the_new_version() {
    for checkpoint in Checkpoint::APPLY {
        let context = checkpoint.as_str();
        let fixture = Fixture::new();
        let v1 = UpdateSource::Directory(fixture.bundle_dir("v1", &Spec::new("0.1.0"), true));
        interrupt_at(&fixture, &v1, checkpoint);
        let expected = checkpoint.after_switch().then_some("0.1.0");
        assert_eq!(fixture.active_version().as_deref(), expected, "{context}");
        let again = run(&jobs(&fixture), &v1, fixture.root());
        assert_eq!(again.state, JobState::Completed, "{context}: {again:?}");
        assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
        assert_eq!(fixture.version_dirs().len(), 1, "{context}");
        assert!(fixture.staging_entries().is_empty(), "{context}");
    }
}

/// A package that says it is larger than any drive.
#[test]
fn a_package_larger_than_the_drive_is_refused_before_it_is_copied() {
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let before = installed(&fixture);
    let dir = fixture.bundle_dir("huge", &Spec::new("0.2.0"), false);
    let (mut manifest, _) = read_manifest(&dir).unwrap();
    let size = 1_u64 << 60;
    let license = manifest
        .files
        .iter_mut()
        .find(|file| file.role == FileRole::Doc);
    license.unwrap().size = size;
    fs::write(dir.join(MANIFEST_FILE_NAME), manifest.to_json().unwrap()).unwrap();
    sign(&dir, &fixture.key);
    let job = run(
        &jobs(&fixture),
        &UpdateSource::Directory(dir),
        fixture.root(),
    );
    assert_eq!(failure(&job), (JobErrorCode::LowSpace, "low_space"));
    let error = job.error.as_ref().unwrap();
    assert!(error.required_bytes.unwrap() > size);
    assert!((1..size).contains(&error.available_bytes.unwrap()));
    assert_eq!(job.phase, Phase::Check);
    assert_eq!(installed(&fixture), before);
    assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
}

/// The drive disappears at `checkpoint` and comes back after the job has ended.
fn unplug_at(
    fixture: &Fixture,
    source: &UpdateSource,
    checkpoint: Checkpoint,
    unplug: Arc<dyn Fn() + Send + Sync>,
    left: &dyn Fn(),
    plug_in: &dyn Fn(),
) {
    let context = checkpoint.as_str();
    let faulty = jobs(fixture).with_faults(move |reached| {
        if reached == checkpoint {
            unplug();
        }
        Ok(())
    });
    let job = run(&faulty, source, fixture.root());
    assert_eq!(
        failure(&job),
        (JobErrorCode::DriveRemoved, "drive_removed"),
        "{context}"
    );
    left();
    let last = faulty.status(&job.id).unwrap();
    assert_eq!(last, job, "the program still knows how it ended");
    let gone = jobs(fixture).start(source.clone(), fixture.root());
    assert_eq!(gone.unwrap_err().code, JobErrorCode::DriveRemoved);
    plug_in();

    let expected = if checkpoint.after_switch() {
        "0.2.0"
    } else {
        "0.1.0"
    };
    assert_eq!(
        fixture.active_version().as_deref(),
        Some(expected),
        "{context}"
    );
    let again = run(&jobs(fixture), source, fixture.root());
    assert_eq!(again.state, JobState::Completed, "{context}: {again:?}");
    assert_eq!(fixture.active_version().as_deref(), Some("0.2.0"));
    assert_eq!(fixture.version_dirs().len(), 2, "{context}");
    assert!(fixture.staging_entries().is_empty(), "{context}");
}

#[test]
fn a_drive_that_is_gone_ends_the_job_and_the_next_one_continues() {
    for checkpoint in Checkpoint::APPLY {
        let fixture = Fixture::new();
        fixture.install("0.1.0");
        let v2 = UpdateSource::LocalFile(fixture.package("v2", &Spec::new("0.2.0")));
        // Without its manifest, the folder is what an unplugged drive leaves.
        let manifest = fixture.root().join(aidex_drive::MANIFEST_FILE_NAME);
        let elsewhere = fixture.out.path().join("manifest");
        let unplug = {
            let (manifest, elsewhere) = (manifest.clone(), elsewhere.clone());
            Arc::new(move || {
                fs::copy(&manifest, &elsewhere).unwrap();
                fs::remove_file(&manifest).unwrap();
            })
        };
        unplug_at(&fixture, &v2, checkpoint, unplug, &|| {}, &|| {
            fs::copy(&elsewhere, &manifest).unwrap();
        });
    }
}

#[test]
fn a_cancel_writes_nothing_where_an_unplugged_drive_was() {
    for checkpoint in &Checkpoint::APPLY[..5] {
        let context = checkpoint.as_str();
        let fixture = Fixture::new();
        fixture.install("0.1.0");
        let v2 = UpdateSource::LocalFile(fixture.package("v2", &Spec::new("0.2.0")));
        let stepped = Stepped::new(&fixture);
        let id = stepped.jobs.start(v2.clone(), fixture.root()).unwrap().id;
        stepped.until(*checkpoint);
        assert!(stepped.jobs.cancel(&id), "{context}");
        // As above: without its manifest, the folder stands for the empty mount point.
        let manifest = fixture.root().join(aidex_drive::MANIFEST_FILE_NAME);
        let content = fs::read(&manifest).unwrap();
        fs::remove_file(&manifest).unwrap();
        let before = fixture.tree();
        let ended = stepped.finish(&id);
        assert_eq!(ended.state, JobState::Cancelled, "{context}: {ended:?}");
        assert_eq!(fixture.tree(), before, "{context}");

        fs::write(&manifest, content).unwrap();
        assert_eq!(fixture.active_version().as_deref(), Some("0.1.0"));
        let again = run(&jobs(&fixture), &v2, fixture.root());
        assert_eq!(again.state, JobState::Completed, "{context}: {again:?}");
        assert!(fixture.staging_entries().is_empty(), "{context}");
    }
}

/// Without rights to write, whoever runs the tests.
#[cfg(unix)]
#[test]
fn a_drive_that_belongs_to_someone_else_is_read_only() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new();
    fixture.install("0.1.0");
    let before = installed(&fixture);
    let v2 = UpdateSource::LocalFile(fixture.package("v2", &Spec::new("0.2.0")));
    // Its folder for the lock is not there yet either.
    fs::remove_dir_all(fixture.root().join(".aidex/runtime")).unwrap();
    let folders = [".aidex", "app/staging", "app", ""];
    let set = |mode: u32| {
        for folder in folders {
            let path = fixture.root().join(folder);
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        }
    };
    set(0o555);
    if fs::write(fixture.root().join("probe"), "").is_ok() {
        // The administrator may write anywhere; `mounts.rs` covers that case.
        set(0o755);
        return;
    }
    let job = run(&jobs(&fixture), &v2, fixture.root());
    set(0o755);
    assert_eq!(failure(&job), (JobErrorCode::ReadOnly, "read_only"));
    assert_eq!(installed(&fixture), before);
    let job = run(&jobs(&fixture), &v2, fixture.root());
    assert_eq!(job.state, JobState::Completed, "{job:?}");
}

#[test]
fn an_unsigned_bundle_written_by_hand_is_not_installed_by_any_option_of_a_job() {
    // `ApplyOptions` can accept unsigned packages for development; jobs have no way to.
    let fixture = Fixture::new();
    let dir = fixture.out.path().join("by-hand");
    write_bundle(&dir, &Spec::new("9.9.9"));
    let job = run(
        &jobs(&fixture),
        &UpdateSource::Directory(dir),
        fixture.root(),
    );
    assert_eq!(failure(&job), (JobErrorCode::NotSigned, "unsigned"));
}
