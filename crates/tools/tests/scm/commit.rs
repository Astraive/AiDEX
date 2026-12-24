//! `scm.commit`.

use std::sync::Arc;

use aidex_tools::{
    CancelToken, DirectLauncher, LaunchError, LaunchOutcome, LaunchRequest, ProcessLauncher,
};

use super::*;

/// Another program that runs git at the moment AiDEX is about to run its `before`.
struct Meddler {
    before: &'static str,
    path: std::path::PathBuf,
    does: &'static [&'static [&'static str]],
}

impl ProcessLauncher for Meddler {
    fn can_contain(&self) -> bool {
        false
    }

    fn launch(
        &self,
        request: &LaunchRequest,
        cancel: &CancelToken,
    ) -> Result<LaunchOutcome, LaunchError> {
        if request.args().iter().any(|arg| arg == self.before) {
            for args in self.does {
                git(&self.path, args);
            }
        }
        DirectLauncher::new().launch(request, cancel)
    }
}

fn commit_with(
    repo: &Repo,
    before: &'static str,
    does: &'static [&'static [&'static str]],
) -> Result<Value, ToolError> {
    let input = repo.now(json!({"message": "mine"}));
    let ctx = repo.0.ctx().with_launcher(Arc::new(Meddler {
        before,
        path: repo.path().to_owned(),
        does,
    }));
    let plan = repo.0.plan_in(&ctx, "scm.commit", input)?;
    repo.0.execute(&ctx, &plan).map(|output| output.content)
}

#[test]
fn a_commit_holds_nothing_that_was_staged_or_committed_meanwhile() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n"), ("b.txt", "b\n")]) else {
        return;
    };
    repo.write("a.txt", "a2\n");
    repo.git(&["add", "a.txt"]);
    repo.write("b.txt", "b2\n");
    let head = || repo.git(&["rev-parse", "HEAD"]).trim().to_owned();
    let first = head();
    let stage: &[&[&str]] = &[&["add", "b.txt"]];
    let refused = commit_with(&repo, "write-tree", stage).unwrap_err();
    assert_eq!((refused.reason(), head()), ("stale", first.clone()));
    repo.git(&["reset", "-q", "b.txt"]);

    // Once the changes are checked, later ones stay staged for the next commit.
    let done = commit_with(&repo, "commit-tree", stage).unwrap();
    assert_eq!(done["oid"], head());
    assert_eq!(
        repo.git(&["show", "--format=", "--name-only", "HEAD"]),
        "a.txt\n"
    );
    assert_eq!(repo.git(&["diff", "--cached", "--name-only"]), "b.txt\n");
    assert_eq!(repo.git(&["rev-parse", "HEAD^"]).trim(), first);
    assert_eq!(
        repo.git(&["log", "-1", "-g", "--format=%gs"]),
        "commit: mine\n"
    );

    let commit: &[&[&str]] = &[&["commit", "-q", "--allow-empty", "-m", "theirs"]];
    let refused = commit_with(&repo, "update-ref", commit).unwrap_err();
    assert_eq!(refused.reason(), "stale");
    assert_eq!(repo.git(&["log", "-1", "--format=%s"]), "theirs\n");
}

#[test]
fn every_kind_of_staged_change_can_be_committed() {
    let Some(library) = Repo::new(&[("lib.txt", "1\n")]) else {
        return;
    };
    let Some(repo) = Repo::empty() else { return };
    repo.git(&["init", "-q", "-b", "main"]);
    repo.git(&["config", "user.name", "AiDEX Test"]);
    repo.git(&["config", "user.email", "test@example.invalid"]);
    repo.write("moved.txt", lines(20));
    repo.write("gone.txt", "g\n");
    let commit = |message: &str| {
        repo.git(&["add", "-A"]);
        let staged = repo.git(&["write-tree"]);
        repo.ok("scm.commit", repo.now(json!({ "message": message })));
        assert_eq!(repo.git(&["rev-parse", "HEAD^{tree}"]), staged);
        assert_eq!(repo.status()["entries"], json!([]));
    };
    commit("the first one");
    add_submodule(&repo, library.path());
    repo.git(&["config", "-f", ".gitmodules", "submodule.lib.ignore", "all"]);
    commit("leave the submodule alone");
    // Changes git reports as something else than an edit.
    std::fs::rename(
        repo.path().join("moved.txt"),
        repo.path().join("größe\u{301}.txt"),
    )
    .unwrap();
    std::fs::remove_file(repo.path().join("gone.txt")).unwrap();
    repo.write("gone.txt/now a folder.txt", "x\n");
    repo.write("data.bin", b"\0\x01");
    commit("several");
    let module = repo.path().join("lib");
    git(&module, &["config", "user.name", "AiDEX Test"]);
    git(&module, &["config", "user.email", "test@example.invalid"]);
    git(
        &module,
        &["commit", "-q", "--allow-empty", "-m", "moved on"],
    );
    repo.git(&["add", "--force", "lib"]);
    repo.git(&["update-index", "--chmod=+x", "data.bin"]);
    let staged = repo.git(&["write-tree"]);
    repo.ok("scm.commit", repo.now(json!({"message": "modes"})));
    assert_eq!(repo.git(&["rev-parse", "HEAD^{tree}"]), staged);
}

#[test]
fn a_squashed_merge_leaves_no_message_behind() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
        return;
    };
    repo.git(&["switch", "-qc", "other"]);
    repo.write("b.txt", "b\n");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-qm", "other"]);
    repo.git(&["switch", "-q", "main"]);
    repo.git(&["merge", "-q", "--squash", "other"]);
    let done = repo.ok("scm.commit", repo.now(json!({"message": "squashed"})));
    assert_eq!(done["oid"], json!(repo.git(&["rev-parse", "HEAD"]).trim()));
    assert_eq!(repo.git(&["log", "-1", "--format=%s"]), "squashed\n");
    assert!(!repo.path().join(".git/SQUASH_MSG").exists());
}

#[test]
fn a_commit_holds_exactly_what_is_staged() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n"), ("b.txt", "b\n")]) else {
        return;
    };
    repo.write("a.txt", "a2\n");
    repo.git(&["add", "a.txt"]);
    repo.write("a.txt", "a3\n");
    repo.write("b.txt", "b2\n");
    assert_eq!(
        repo.status()["identity"],
        json!({"name": "AiDEX Test", "email": "test@example.invalid"})
    );
    let message = "Größe ändern\n\n# not a comment\n- a point\n";
    let done = repo.ok("scm.commit", repo.now(json!({ "message": message })));
    assert_eq!(done["oid"], json!(repo.git(&["rev-parse", "HEAD"]).trim()));
    assert_eq!(done["state"], repo.state());
    assert_eq!(repo.git(&["show", "HEAD:a.txt"]), "a2\n");
    assert_eq!(repo.git(&["show", "HEAD:b.txt"]), "b\n");
    assert_eq!(
        repo.git(&["log", "-1", "--format=%B"]).trim_end(),
        message.trim_end()
    );
    assert_eq!(repo.git(&["log", "-1", "--format=%an"]), "AiDEX Test\n");
    assert_eq!(repo.0.read("a.txt"), "a3\n");
    assert_eq!(
        repo.refused("scm.commit", repo.now(json!({"message": "again"}))),
        "no_changes"
    );
    for message in ["", " \n", "a\0b"] {
        assert_eq!(
            repo.refused("scm.commit", repo.now(json!({ "message": message }))),
            "invalid_input"
        );
    }
}

#[test]
fn a_subject_can_be_in_any_script() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
        return;
    };
    for subject in [
        "Add café menu",
        "Menü überarbeiten für Zoë",
        "修复登录问题",
        "见https://git.example/1",
        "Release 🎉",
        "wait…",
        "\"größeü\" (語);",
    ] {
        repo.write("a.txt", subject);
        repo.git(&["add", "a.txt"]);
        let done = repo.ok("scm.commit", repo.now(json!({ "message": subject })));
        assert_eq!(done["oid"], json!(repo.git(&["rev-parse", "HEAD"]).trim()));
        let log = repo.git(&["log", "-1", "-g", "--format=%s%n%gs"]);
        assert_eq!(log, format!("{subject}\ncommit: {subject}\n"));
    }
}

#[test]
fn a_commit_needs_a_name_from_the_repository_or_the_user() {
    let Some(repo) = Repo::empty() else { return };
    repo.git(&["init", "-q", "-b", "main"]);
    repo.write("a.txt", "a\n");
    repo.git(&["add", "a.txt"]);
    // The machine may configure one of its own, which the launcher of these tests sees.
    repo.git(&["config", "user.name", ""]);
    assert_eq!(repo.status()["identity"], Value::Null);
    let before = repo.fingerprint();
    assert_eq!(
        repo.refused("scm.commit", repo.now(json!({"message": "first"}))),
        "identity_unknown"
    );
    let odd = json!({"message": "first", "author": {"name": "A <b>", "email": "a@b"}});
    assert_eq!(repo.refused("scm.commit", repo.now(odd)), "invalid_input");
    assert_eq!(repo.fingerprint(), before);
    let author = json!({"name": "Ada Example", "email": "ada@example.invalid"});
    repo.ok(
        "scm.commit",
        repo.now(json!({"message": "first", "author": author})),
    );
    assert_eq!(
        repo.git(&["log", "-1", "--format=%an <%ae> %cn <%ce>"]),
        "Ada Example <ada@example.invalid> Ada Example <ada@example.invalid>\n"
    );
}

#[test]
fn a_commit_without_a_branch_must_be_meant() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
        return;
    };
    repo.git(&["switch", "-q", "--detach"]);
    repo.write("a.txt", "b\n");
    repo.git(&["add", "a.txt"]);
    let before = repo.fingerprint();
    assert_eq!(
        repo.refused("scm.commit", repo.now(json!({"message": "lost"}))),
        "detached_head"
    );
    assert_eq!(repo.fingerprint(), before);
    repo.ok(
        "scm.commit",
        repo.now(json!({"message": "meant", "allow_detached": true})),
    );
}

#[test]
fn a_merge_is_committed_once_its_conflicts_are_resolved() {
    let Some(repo) = Repo::new(&[("f.txt", "base\n")]) else {
        return;
    };
    conflict(&repo);
    let input = json!({"message": "merge other"});
    assert_eq!(
        repo.refused("scm.commit", repo.now(input.clone())),
        "conflicted"
    );
    // Keeping our side leaves nothing staged, and the merge is still to be recorded.
    repo.write("f.txt", "ours\n");
    repo.ok(
        "scm.stage",
        repo.now(json!({"all": true, "mark_resolved": true})),
    );
    assert_eq!(repo.status()["staged"], 0);
    repo.ok("scm.commit", repo.now(input));
    assert_eq!(
        repo.git(&["log", "-1", "--format=%P"]).split(' ').count(),
        2
    );
    assert_eq!(repo.status()["operation"], Value::Null);
}

#[cfg(unix)]
#[test]
fn hooks_are_reported_and_never_run() {
    use std::os::unix::fs::PermissionsExt;

    let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
        return;
    };
    let hook = |path: &str, mode: u32| {
        repo.write(path, "#!/bin/sh\ntouch hook-ran\nexit 1\n");
        let path = repo.path().join(path);
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    hook(".git/hooks/pre-commit", 0o755);
    hook(".git/hooks/commit-msg", 0o644);
    hook(".git/hooks/post-commit", 0o755);
    assert_eq!(
        repo.status()["skipped_hooks"],
        json!(["pre-commit", "post-commit"])
    );
    repo.write("a.txt", "b\n");
    repo.ok("scm.stage", repo.now(json!({"all": true})));
    let done = repo.ok("scm.commit", repo.now(json!({"message": "one"})));
    assert_eq!(done["skipped_hooks"], json!(["pre-commit", "post-commit"]));
    assert!(!repo.path().join("hook-ran").exists());

    hook(".husky/pre-commit", 0o755);
    repo.git(&["config", "core.hooksPath", ".husky"]);
    assert_eq!(repo.status()["skipped_hooks"], json!(["pre-commit"]));
    repo.git(&["config", "core.hooksPath", "/etc"]);
    assert_eq!(repo.status()["skipped_hooks"], json!(["core.hooksPath"]));
}
