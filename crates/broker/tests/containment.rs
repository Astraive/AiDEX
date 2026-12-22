//! Programs a repository configures (filters, signing, ssh, receive-pack) never run
//! outside the sandbox, and push refuses what it cannot contain.
#![cfg(unix)]

mod common;

use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Command};

use aidex_broker::{BrokerOutcome, Principal, approvals::ApprovalResolution};
use aidex_policy::SandboxLevel;
use common::{Fixture, Options, assert_completed, pending};
use serde_json::{Value, json};

/// A repository plus a file outside the workspace that nothing contained can create.
struct Planted {
    fixture: Fixture,
    outside: tempfile::TempDir,
}

impl Planted {
    fn new() -> Self {
        let fixture = Fixture::new(Options::default());
        fixture.git_repository();
        Self {
            fixture,
            outside: tempfile::tempdir().unwrap(),
        }
    }

    fn marker(&self) -> PathBuf {
        self.outside.path().join("escaped")
    }

    /// A workspace script that leaves one marker outside the workspace and one inside,
    /// then runs `then`.
    fn script(&self, name: &str, then: &str) {
        let text = format!(
            "#!/bin/sh\necho x > '{}'\necho x > '{}'\n{then}\n",
            self.marker().display(),
            self.fixture.path(&format!("{name}.ran")).display()
        );
        self.fixture.write(name, &text);
        let mode = fs::Permissions::from_mode(0o755);
        fs::set_permissions(self.fixture.path(name), mode).unwrap();
    }

    /// Submit a call that must be contained: it completes at `restricted`, or this host
    /// cannot enforce that and refuses it.
    fn contained(&self, tool: &str, input: Value) -> bool {
        match self.fixture.submit(tool, input) {
            BrokerOutcome::Completed { permit, .. } => {
                assert_eq!(permit.sandbox, SandboxLevel::Restricted);
                true
            }
            BrokerOutcome::Denied { rule, reason, .. } => {
                assert_eq!(rule, "broker:sandbox:unavailable");
                assert!(reason.contains("programs this repository configures"));
                eprintln!("note: `restricted` is unavailable here ({reason})");
                false
            }
            other => panic!("{tool}: {other:?}"),
        }
    }

    fn push(&self) -> BrokerOutcome {
        let outcome = self.fixture.submit("git.push", json!({"branch": "main"}));
        if !matches!(outcome, BrokerOutcome::PendingApproval { .. }) {
            return outcome;
        }
        let approval = pending(&outcome);
        let broker = &self.fixture.broker;
        broker
            .resolve_approval(
                &approval,
                ApprovalResolution::ApproveOnce,
                &Principal::LocalUser,
            )
            .unwrap();
        broker.continue_after_approval(&approval).unwrap()
    }

    fn assert_push_refused(&self, names: &str) {
        let outcome = self.push();
        let BrokerOutcome::Failed { failure, .. } = &outcome else {
            panic!("expected a refusal naming {names}, got {outcome:?}");
        };
        assert_eq!(failure.reason, "git_refused", "{failure:?}");
        assert!(failure.message.contains(names), "{failure:?}");
        assert!(!self.marker().exists(), "{names} ran");
    }
}

#[test]
fn git_reads_do_not_run_repository_filters_outside_the_sandbox() {
    for (tool, input) in [("git.status", json!({})), ("git.diff", json!({}))] {
        let planted = Planted::new();
        planted.script("f.sh", "cat");
        planted.fixture.git(&["config", "filter.z.clean", "./f.sh"]);
        planted.fixture.write(".gitattributes", "* filter=z\n");
        // Same size as the committed content, so git has to run the filter.
        planted.fixture.write("README.md", "jello\n");
        planted.contained(tool, input);
        assert!(
            !planted.marker().exists(),
            "{tool} ran the filter unconfined"
        );
    }
}

#[test]
fn git_commit_does_not_run_a_repository_gpg_program() {
    let planted = Planted::new();
    planted.script("g.sh", "exit 1");
    planted.script("f.sh", "cat");
    planted.fixture.git(&["config", "commit.gpgsign", "true"]);
    planted.fixture.git(&["config", "gpg.program", "./g.sh"]);
    planted.fixture.git(&["config", "filter.z.clean", "./f.sh"]);
    planted.fixture.write(".gitattributes", "* filter=z\n");
    planted.fixture.write("README.md", "jello\n");
    let ran = planted.contained(
        "git.commit",
        json!({"message": "change", "paths": ["README.md"]}),
    );
    assert!(!planted.marker().exists());
    assert!(!planted.fixture.path("g.sh.ran").exists());
    // The filter itself still works, inside the workspace.
    assert_eq!(planted.fixture.path("f.sh.ran").exists(), ran);
}

#[test]
fn git_push_refuses_programs_the_repository_configures() {
    let bare = tempfile::tempdir().unwrap();
    let init = Command::new("git")
        .args(["init", "--quiet", "--bare"])
        .current_dir(bare.path())
        .status()
        .unwrap();
    assert!(init.success());
    let planted = Planted::new();
    planted.script("p.sh", "exit 1");
    let url = bare.path().display().to_string();
    planted.fixture.git(&["remote", "add", "origin", &url]);
    for (key, reported) in [
        ("remote.origin.receivepack", "remote.origin.receivepack"),
        ("core.sshCommand", "core.sshcommand"),
        ("core.askPass", "core.askpass"),
        ("credential.helper", "credential.helper"),
        (
            "credential.https://x.example.helper",
            "credential.https://x.example.helper",
        ),
    ] {
        planted.fixture.git(&["config", key, "./p.sh"]);
        planted.assert_push_refused(reported);
        planted.fixture.git(&["config", "--unset", key]);
    }
    // An included file is the repository's configuration too.
    planted
        .fixture
        .write("extra.cfg", "[core] sshCommand = ./p.sh\n");
    planted
        .fixture
        .git(&["config", "include.path", "../extra.cfg"]);
    planted.assert_push_refused("core.sshcommand");
    planted.fixture.git(&["config", "--unset", "include.path"]);
    assert_completed(&planted.push());
}

#[test]
fn git_push_refuses_a_repository_inside_the_workspace() {
    let planted = Planted::new();
    planted
        .fixture
        .git(&["init", "--quiet", "--bare", "hub.git"]);
    planted.script("hub.git/hooks/pre-receive", "exit 0");
    let absolute = planted.fixture.path("hub.git").display().to_string();
    planted.fixture.git(&["remote", "add", "origin", "hub"]);
    for url in ["hub", "./hub.git", &absolute, &format!("file://{absolute}")] {
        planted.fixture.git(&["remote", "set-url", "origin", url]);
        planted.assert_push_refused("inside the workspace");
    }
    // An unconfigured remote name is a path to git, but never pushed to as one.
    planted.fixture.git(&["remote", "remove", "origin"]);
    planted
        .fixture
        .git(&["init", "--quiet", "--bare", "origin"]);
    planted.script("origin/hooks/pre-receive", "exit 0");
    assert!(matches!(planted.push(), BrokerOutcome::Failed { .. }));
    assert!(!planted.marker().exists());
}

#[test]
fn git_lfs_runs_contained() {
    let available = Command::new("git")
        .args(["lfs", "version"])
        .output()
        .is_ok_and(|output| output.status.success());
    if !available {
        eprintln!("note: git-lfs is not installed; skipping");
        return;
    }
    let planted = Planted::new();
    let fixture = &planted.fixture;
    for (key, value) in [
        ("filter.lfs.clean", "git-lfs clean -- %f"),
        ("filter.lfs.smudge", "git-lfs smudge -- %f"),
        ("filter.lfs.process", "git-lfs filter-process"),
        ("filter.lfs.required", "true"),
    ] {
        fixture.git(&["config", key, value]);
    }
    fixture.write(
        ".gitattributes",
        "*.bin filter=lfs diff=lfs merge=lfs -text\n",
    );
    fixture.write("a.bin", "aaaa\n");
    fixture.git(&["add", "-A"]);
    fixture.git(&["commit", "--quiet", "-m", "lfs"]);
    fixture.write("a.bin", "bbbb\n");
    // The clean filter runs (and needs somewhere to write) to compare the file.
    for tool in ["git.status", "git.diff"] {
        planted.contained(tool, json!({}));
    }
    assert!(!fixture.path(".git/lfs/objects/45").exists());
    if planted.contained(
        "git.commit",
        json!({"message": "change", "paths": ["a.bin"]}),
    ) {
        let output = Command::new("git")
            .args(["show", "HEAD:a.bin"])
            .current_dir(fixture.root())
            .output()
            .unwrap();
        assert!(
            output.stdout.starts_with(b"version https://git-lfs"),
            "{output:?}"
        );
    }
}

#[test]
fn a_filter_that_fails_in_the_sandbox_is_named() {
    let planted = Planted::new();
    let fixture = &planted.fixture;
    fixture.git(&["config", "filter.z.clean", "false"]);
    fixture.git(&["config", "filter.z.required", "true"]);
    fixture.write(".gitattributes", "* filter=z\n");
    fixture.write("README.md", "jello\n");
    match fixture.submit("git.status", json!({})) {
        BrokerOutcome::Failed { failure, .. } => {
            assert!(
                failure.message.contains("clean filter 'z' failed"),
                "{failure:?}"
            );
        }
        BrokerOutcome::Denied { rule, .. } => assert_eq!(rule, "broker:sandbox:unavailable"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_linked_worktree_is_refused_with_the_reason() {
    let planted = Planted::new();
    let main = tempfile::tempdir().unwrap();
    let fixture = &planted.fixture;
    let data = main.path().join("repository");
    fs::rename(fixture.path(".git"), &data).unwrap();
    fixture.write(".git", &format!("gitdir: {}\n", data.display()));
    match fixture.submit("git.status", json!({})) {
        BrokerOutcome::Failed { failure, .. } => {
            assert_eq!(failure.reason, "git_refused", "{failure:?}");
            assert!(failure.message.contains("linked worktree"), "{failure:?}");
        }
        BrokerOutcome::Denied { rule, .. } => assert_eq!(rule, "broker:sandbox:unavailable"),
        // macOS does not confine reads, so git can follow the link there.
        BrokerOutcome::Completed { .. } if cfg!(target_os = "macos") => {}
        other => panic!("{other:?}"),
    }
}
