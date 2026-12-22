//! Programs a repository configures (filters, signing, ssh, receive-pack) never run
//! outside the sandbox: push refuses what it cannot contain, and so does every git tool
//! on a host without the `restricted` sandbox.
#![cfg(unix)]

mod common;

use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Command};

use aidex_broker::{BrokerOutcome, Principal, approvals::ApprovalResolution};
use aidex_policy::{Profile, SandboxLevel};
use aidex_sandbox::Sandbox;
use aidex_tools::sandbox_can_contain;
use common::{Fixture, HELPER, Options, assert_completed, pending};
use serde_json::{Value, json};

/// Whether this host enforces `restricted` without network.
fn host_contains() -> bool {
    sandbox_can_contain(&Sandbox::new(HELPER))
}

/// A repository plus a file outside the workspace that nothing contained can create.
struct Planted {
    fixture: Fixture,
    outside: tempfile::TempDir,
}

impl Planted {
    fn new() -> Self {
        Self::with(Options::default())
    }

    /// The same on a host that enforces no more than `brokered`.
    #[cfg(target_os = "linux")]
    fn unrestricted(helper: &tempfile::TempDir) -> Self {
        Self::with(Options {
            sandbox: common::unrestricted_sandbox(helper.path()),
            ..Options::default()
        })
    }

    fn with(options: Options) -> Self {
        let fixture = Fixture::new(options);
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

    /// Submit a call in a repository that configures programs: it completes at
    /// `restricted`, or this host cannot enforce that and refuses it.
    fn contained(&self, tool: &str, input: Value) -> bool {
        match self.fixture.submit(tool, input) {
            BrokerOutcome::Completed { permit, .. } => {
                assert_eq!(permit.sandbox, SandboxLevel::Restricted);
                true
            }
            BrokerOutcome::Failed { failure, .. } if !host_contains() => {
                assert_eq!(failure.reason, "git_refused", "{failure:?}");
                eprintln!("note: `restricted` is unavailable here");
                false
            }
            BrokerOutcome::Denied { rule, reason, .. } => {
                assert_eq!(rule, "broker:sandbox:unavailable");
                assert!(
                    tool == "shell.exec" || reason.contains("programs this repository configures")
                );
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
fn git_reads_through_the_shell_do_not_run_repository_filters_outside_the_sandbox() {
    for input in [
        json!({"program": "git", "args": ["status"]}),
        json!({"program": "git", "args": ["diff"]}),
        json!({"shell": true, "command": "ls && git status --short"}),
    ] {
        let planted = Planted::new();
        planted.script("f.sh", "cat");
        planted.fixture.git(&["config", "filter.z.clean", "./f.sh"]);
        planted.fixture.write(".gitattributes", "* filter=z\n");
        planted.fixture.write("README.md", "jello\n");
        let ran = planted.contained("shell.exec", input.clone());
        assert!(
            !planted.marker().exists(),
            "{input} ran the filter unconfined"
        );
        assert_eq!(planted.fixture.path("f.sh.ran").exists(), ran, "{input}");
    }
}

#[test]
fn a_layer_rule_can_ask_instead_where_no_sandbox_is_available() {
    let rule = r#"
schema_version = 1
scope = "global"

[[rules]]
id = "ask-git"
action = "shell.exec"
verdict = "require_approval"
[rules.when]
only_programs = ["git"]
max_risk = "low"
"#;
    let fixture = Fixture::new(Options::default().document("10-git.toml", rule));
    fixture.git_repository();
    let outcome = fixture.submit(
        "shell.exec",
        json!({"program": "git", "args": ["status", "--short"]}),
    );
    let approval = pending(&outcome);
    fixture
        .broker
        .resolve_approval(
            &approval,
            ApprovalResolution::ApproveOnce,
            &Principal::LocalUser,
        )
        .unwrap();
    match fixture.broker.continue_after_approval(&approval).unwrap() {
        BrokerOutcome::Completed { permit, .. } => {
            assert_eq!(permit.sandbox, SandboxLevel::Brokered);
        }
        other => panic!("{other:?}"),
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
        ("hook.x.command", "hook.x.command"),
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
        BrokerOutcome::Failed { failure, .. } if !host_contains() => {
            assert_eq!(failure.reason, "git_refused", "{failure:?}");
        }
        BrokerOutcome::Failed { failure, .. } => {
            assert!(
                failure.message.contains("clean filter 'z' failed"),
                "{failure:?}"
            );
        }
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
        // macOS does not confine reads, so git can follow the link there, as it can on a
        // host without the sandbox.
        BrokerOutcome::Completed { .. } if cfg!(target_os = "macos") || !host_contains() => {}
        other => panic!("{other:?}"),
    }
}

/// The git tools with an input that makes each inspect or change the repository.
#[cfg(target_os = "linux")]
fn contained_tools() -> [(&'static str, Value); 6] {
    [
        ("git.status", json!({})),
        ("git.diff", json!({})),
        ("git.log", json!({})),
        ("git.show", json!({"rev": "HEAD"})),
        ("git.branch", json!({})),
        (
            "git.commit",
            json!({"message": "change", "paths": ["README.md"]}),
        ),
    ]
}

#[cfg(target_os = "linux")]
fn assert_refused(outcome: &BrokerOutcome, naming: &str) {
    let BrokerOutcome::Failed { failure, .. } = outcome else {
        panic!("expected a refusal naming {naming}, got {outcome:?}");
    };
    assert_eq!(failure.reason, "git_refused", "{failure:?}");
    assert!(failure.message.contains(naming), "{failure:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn git_tools_work_where_restricted_cannot_be_enforced() {
    let helper = tempfile::tempdir().unwrap();
    let planted = Planted::unrestricted(&helper);
    let fixture = &planted.fixture;
    // Configured commands that git's own options switch off are no reason to refuse.
    planted.script("p.sh", "exit 1");
    planted.script(".git/hooks/pre-commit", "exit 1");
    planted.script(".git/hooks/post-commit", "exit 1");
    fixture.write(".gitattributes", "* diff=z\n");
    for (key, value) in [
        ("core.fsmonitor", "./p.sh"),
        ("core.pager", "./p.sh"),
        ("diff.external", "./p.sh"),
        ("diff.z.textconv", "./p.sh"),
        ("diff.z.command", "./p.sh"),
        ("log.showSignature", "true"),
        ("commit.gpgsign", "true"),
        ("http.proxy", "http://127.0.0.1:1"),
    ] {
        fixture.git(&["config", key, value]);
    }
    fixture.write("README.md", "jello\n");
    for (tool, input) in contained_tools() {
        let explained = fixture
            .broker
            .explain(&common::agent_call(tool, input.clone()))
            .unwrap();
        assert_eq!(explained.sandbox_unavailable, None, "{tool}");
        let BrokerOutcome::Completed { permit, output, .. } = fixture.submit(tool, input) else {
            panic!("{tool} did not run");
        };
        assert_eq!(permit.sandbox, SandboxLevel::Brokered, "{tool}");
        if tool == "git.diff" {
            let diff = output.content["diff"].as_str().unwrap();
            assert!(diff.contains("+jello"), "{diff}");
        }
    }
    assert!(!planted.marker().exists());
}

#[cfg(target_os = "linux")]
#[test]
fn without_the_sandbox_a_repository_that_configures_programs_is_refused() {
    let helper = tempfile::tempdir().unwrap();
    let planted = Planted::unrestricted(&helper);
    let fixture = &planted.fixture;
    planted.script("f.sh", "cat");
    fixture.write(".gitattributes", "* filter=z\n");
    fixture.write("README.md", "jello\n");
    for key in [
        "filter.z.clean",
        "filter.z.smudge",
        "filter.z.process",
        "gpg.program",
        "gpg.ssh.program",
        "gpg.ssh.defaultkeycommand",
        "gc.recentobjectshook",
        "lfs.extension.x.clean",
    ] {
        fixture.git(&["config", key, "./f.sh"]);
        for (tool, input) in contained_tools() {
            assert_refused(&fixture.submit(tool, input), key);
        }
        fixture.git(&["config", "--unset", key]);
    }
    // An included file is the repository's configuration too.
    fixture.write("extra.cfg", "[filter \"z\"] clean = ./f.sh\n");
    fixture.git(&["config", "include.path", "../extra.cfg"]);
    for (tool, input) in contained_tools() {
        assert_refused(&fixture.submit(tool, input), "filter.z.clean");
    }
    assert!(!planted.marker().exists());
}

#[cfg(target_os = "linux")]
#[test]
fn without_the_sandbox_git_does_not_run_inside_submodules() {
    let helper = tempfile::tempdir().unwrap();
    let planted = Planted::unrestricted(&helper);
    let fixture = &planted.fixture;
    planted.script("f.sh", "cat");
    let filter = fixture.path("f.sh").display().to_string();
    fixture.git(&["init", "--quiet", "sub"]);
    fixture.write("sub/a.txt", "hello\n");
    let identity = ["-c", "user.name=T", "-c", "user.email=t@example.invalid"];
    fixture.git(&["-C", "sub", "add", "a.txt"]);
    let commit = ["-C", "sub", "commit", "--quiet", "-m", "sub"];
    fixture.git(&[identity.as_slice(), &commit].concat());
    fixture.git(&["-c", "advice.addEmbeddedRepo=false", "add", "sub"]);
    fixture.git(&["commit", "--quiet", "-m", "add sub"]);
    fixture.git(&["-C", "sub", "config", "filter.z.clean", &filter]);
    fixture.git(&["config", "submodule.sub.ignore", "none"]);
    fixture.git(&["config", "diff.submodule", "diff"]);
    fixture.write("sub/.gitattributes", "* filter=z\n");
    fixture.write("sub/a.txt", "jello\n");
    fixture.write("README.md", "jello\n");
    assert_refused(
        &fixture.submit("git.commit", json!({"message": "x", "paths": ["sub"]})),
        "submodule",
    );
    for (tool, input) in contained_tools() {
        assert_completed(&fixture.submit(tool, input));
    }
    assert!(!planted.marker().exists());
}

#[cfg(target_os = "linux")]
#[test]
fn without_the_sandbox_git_does_not_fetch_missing_objects() {
    let helper = tempfile::tempdir().unwrap();
    let planted = Planted::unrestricted(&helper);
    let fixture = &planted.fixture;
    planted.script("p.sh", "exit 1");
    let source = tempfile::tempdir().unwrap();
    let url = source.path().display().to_string();
    for (key, value) in [
        ("core.repositoryFormatVersion", "1"),
        ("extensions.partialClone", "origin"),
        ("remote.origin.promisor", "true"),
        ("remote.origin.url", &url),
        ("remote.origin.uploadpack", "./p.sh"),
    ] {
        fixture.git(&["config", key, value]);
    }
    // The committed `hello\n`, which showing the commit needs.
    fs::remove_file(fixture.path(".git/objects/ce/013625030ba8dba906f756967f9e9ca394464a"))
        .unwrap();
    let outcome = fixture.submit("git.show", json!({"rev": "HEAD"}));
    assert!(
        matches!(outcome, BrokerOutcome::Failed { .. }),
        "{outcome:?}"
    );
    assert!(!planted.marker().exists());
}

#[cfg(target_os = "linux")]
#[test]
fn a_profile_that_demands_restricted_still_fails_closed_without_it() {
    let helper = tempfile::tempdir().unwrap();
    let planted = Planted::with(Options {
        sandbox: common::unrestricted_sandbox(helper.path()),
        ..Options::profile(aidex_policy::Profile::Safe)
    });
    let rule = common::assert_denied(&planted.fixture.submit("git.status", json!({})));
    assert_eq!(rule, "broker:sandbox:unavailable");
}

#[test]
fn every_command_is_contained_while_networking_is_off() {
    if !host_contains() {
        eprintln!("note: `restricted` is unavailable here; skipping");
        return;
    }
    for profile in [Profile::Balanced, Profile::Autonomous] {
        let fixture = Fixture::new(Options::profile(profile));
        // Nothing in either line says that it connects.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        fixture.write(
            "x.py",
            &format!("import socket; socket.create_connection(('127.0.0.1', {port}), 5)\n"),
        );
        fixture
            .broker
            .change_policy(
                aidex_broker::PolicyChange::Privacy(aidex_policy::PrivacyMode::AirGapped),
                &Principal::LocalUser,
            )
            .unwrap();
        for (program, args) in [("python3", vec!["x.py"]), ("ls", vec![])] {
            let outcome = fixture.submit("shell.exec", json!({"program": program, "args": args}));
            let BrokerOutcome::Completed { permit, .. } = &outcome else {
                panic!("{program}: {outcome:?}");
            };
            assert_eq!(permit.sandbox, SandboxLevel::Restricted, "{program}");
        }
        assert!(listener.accept().is_err(), "a contained process connected");
    }
}
