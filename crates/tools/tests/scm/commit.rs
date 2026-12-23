//! `scm.commit`.

use super::*;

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
