//! `scm.fetch`, `scm.push_preview`, and `scm.push`, with a bare repository as remote.

use super::*;

struct Remote {
    repo: Repo,
    dir: tempfile::TempDir,
}

impl Remote {
    /// A repository whose `origin` has its `main`.
    fn new() -> Option<Self> {
        let repo = Repo::new(&[("a.txt", "a\n")])?;
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q", "--bare", "-b", "main"]);
        repo.git(&["remote", "add", "origin", dir.path().to_str().unwrap()]);
        repo.git(&["push", "-q", "-u", "origin", "main"]);
        Some(Self { repo, dir })
    }

    fn url(&self) -> &str {
        self.dir.path().to_str().unwrap()
    }

    fn at(&self, branch: &str) -> String {
        let name = format!("refs/heads/{branch}");
        git(
            self.dir.path(),
            &["for-each-ref", "--format=%(objectname)", &name],
        )
        .trim()
        .to_owned()
    }

    fn commit(&self, message: &str) -> String {
        self.repo
            .git(&["commit", "-q", "--allow-empty", "-m", message]);
        self.repo.git(&["rev-parse", "HEAD"]).trim().to_owned()
    }

    /// A commit on the remote's `main` that this repository does not have.
    fn commit_elsewhere(&self) -> String {
        let other = tempfile::tempdir().unwrap();
        git(other.path(), &["clone", "-q", self.url(), "."]);
        git(other.path(), &["config", "user.name", "Other"]);
        git(
            other.path(),
            &["config", "user.email", "other@example.invalid"],
        );
        git(
            other.path(),
            &["commit", "-q", "--allow-empty", "-m", "elsewhere"],
        );
        git(other.path(), &["push", "-q"]);
        self.at("main")
    }
}

/// What `scm.push` needs of a preview.
fn as_previewed(preview: &Value) -> Value {
    json!({
        "branch": preview["branch"],
        "remote": preview["remote"],
        "remote_branch": preview["remote_branch"],
        "digest": preview["digest"],
    })
}

#[test]
fn a_push_sends_what_the_preview_showed() {
    let Some(remote) = Remote::new() else { return };
    let repo = &remote.repo;
    let preview = repo.ok("scm.push_preview", json!({}));
    assert_eq!(
        (&preview["ahead"], &preview["set_upstream"]),
        (&json!(0), &json!(false))
    );
    assert_eq!(
        repo.refused("scm.push", as_previewed(&preview)),
        "nothing_to_push"
    );

    repo.git(&["switch", "-qc", "größe"]);
    remote.commit("one");
    let second = remote.commit("two");
    let preview = repo.ok("scm.push_preview", json!({}));
    assert_eq!(preview["url"], remote.url());
    assert_eq!(
        (&preview["branch"], &preview["remote_branch"]),
        (&json!("größe"), &json!("größe"))
    );
    assert_eq!(
        (&preview["ahead"], &preview["remote_oid"]),
        (&json!(2), &Value::Null)
    );
    assert_eq!(preview["commits"][0]["subject"], "two");
    assert_eq!(remote.at("größe"), "", "a preview sends nothing");
    let pushed = repo.ok("scm.push", as_previewed(&preview));
    assert_eq!(
        (&pushed["oid"], &pushed["upstream_set"]),
        (&json!(second), &json!(true))
    );
    assert_eq!(remote.at("größe"), second);
    let status = repo.status();
    assert_eq!(
        (&status["upstream"], &status["ahead"]),
        (&json!("origin/größe"), &json!(0))
    );
}

#[test]
fn a_commit_with_an_endless_subject_is_shown_cut() {
    let Some(remote) = Remote::new() else { return };
    let repo = &remote.repo;
    repo.write("message", "ü".repeat(1024 * 1024));
    repo.git(&["commit", "-q", "--allow-empty", "-F", "message"]);
    let preview = repo.ok("scm.push_preview", json!({}));
    let branches = repo.ok("scm.branches", json!({}));
    for commit in [&preview["commits"][0], &branches["branches"][0]] {
        let subject = commit["subject"].as_str().unwrap();
        assert!(subject.starts_with("üü") && subject.ends_with('…'));
        assert!(subject.len() <= 512, "{}", subject.len());
    }
}

#[test]
fn a_push_of_something_else_than_previewed_is_refused() {
    let Some(remote) = Remote::new() else { return };
    let repo = &remote.repo;
    let old = remote.at("main");
    remote.commit("one");
    let preview = repo.ok("scm.push_preview", json!({}));
    let input = as_previewed(&preview);
    let mut elsewhere = input.clone();
    elsewhere["remote_branch"] = json!("release");
    assert_eq!(repo.refused("scm.push", elsewhere), "stale");
    remote.commit("two");
    assert_eq!(repo.refused("scm.push", input.clone()), "stale");
    // The remote's address is part of what was shown.
    let preview = repo.ok("scm.push_preview", json!({}));
    let other = tempfile::tempdir().unwrap();
    git(other.path(), &["init", "-q", "--bare"]);
    repo.git(&[
        "remote",
        "set-url",
        "origin",
        other.path().to_str().unwrap(),
    ]);
    assert_eq!(repo.refused("scm.push", as_previewed(&preview)), "stale");
    assert_eq!(git(other.path(), &["for-each-ref"]), "");
    assert_eq!(
        (remote.at("main"), remote.at("release").as_str()),
        (old, "")
    );
}

#[test]
fn a_push_never_overwrites_commits_of_the_remote() {
    let Some(remote) = Remote::new() else { return };
    let repo = &remote.repo;
    let theirs = remote.commit_elsewhere();
    remote.commit("mine");
    repo.git(&["config", "remote.origin.push", "+refs/heads/*:refs/heads/*"]);
    let preview = repo.ok("scm.push_preview", json!({}));
    assert_eq!(
        repo.refused("scm.push", as_previewed(&preview)),
        "push_rejected"
    );
    assert_eq!(remote.at("main"), theirs);
    // Once fetched, the preview says that commits are missing here.
    repo.ok(
        "scm.fetch",
        json!({"remote": "origin", "url": remote.url()}),
    );
    let preview = repo.ok("scm.push_preview", json!({}));
    assert_eq!(
        (&preview["ahead"], &preview["behind"]),
        (&json!(1), &json!(1))
    );
    assert_eq!(
        repo.refused("scm.push", as_previewed(&preview)),
        "push_rejected"
    );
    // A mirror would replace every branch there.
    repo.git(&["config", "remote.origin.mirror", "true"]);
    let preview = repo.ok("scm.push_preview", json!({}));
    repo.refused("scm.push", as_previewed(&preview));
    assert_eq!(remote.at("main"), theirs);
}

#[test]
fn a_fetch_updates_the_copies_of_the_remote_and_nothing_else() {
    let Some(remote) = Remote::new() else { return };
    let repo = &remote.repo;
    let old = repo.git(&["rev-parse", "main"]).trim().to_owned();
    let new = remote.commit_elsewhere();
    let input = json!({"remote": "origin", "url": remote.url()});
    let done = repo.ok("scm.fetch", input.clone());
    assert_eq!(
        done["updated"],
        json!([{"name": "origin/main", "before": old, "after": new}])
    );
    assert_eq!(repo.git(&["rev-parse", "main"]).trim(), old);
    assert_eq!(repo.status()["behind"], 1);
    assert_eq!(repo.ok("scm.fetch", input)["total"], 0);
}

#[test]
fn a_fetch_goes_only_where_the_user_was_told() {
    let Some(remote) = Remote::new() else { return };
    let repo = &remote.repo;
    remote.commit_elsewhere();
    let before = repo.fingerprint();
    let input = json!({"remote": "origin", "url": remote.url()});
    assert_eq!(
        repo.refused(
            "scm.fetch",
            json!({"remote": "origin", "url": "https://git.example/"})
        ),
        "destination_changed"
    );
    assert_eq!(
        repo.refused(
            "scm.fetch",
            json!({"remote": "nobody", "url": remote.url()})
        ),
        "remote_not_found"
    );
    assert_eq!(
        repo.refused(
            "scm.fetch",
            json!({"remote": remote.url(), "url": remote.url()})
        ),
        "invalid_input"
    );
    repo.git(&[
        "config",
        "url.https://elsewhere.example/.insteadOf",
        remote.url(),
    ]);
    assert_eq!(
        repo.refused("scm.fetch", input.clone()),
        "unclear_destination"
    );
    assert_eq!(
        repo.refused("scm.push_preview", json!({})),
        "unclear_destination"
    );
    assert_eq!(
        repo.ok("scm.branches", json!({}))["remotes"][0]["fetch_url"],
        Value::Null
    );
    repo.git(&[
        "config",
        "--remove-section",
        "url.https://elsewhere.example/",
    ]);
    // A fetch that would move local branches is not a fetch the user asked for.
    repo.git(&[
        "config",
        "--add",
        "remote.origin.fetch",
        "+refs/heads/*:refs/heads/*",
    ]);
    assert_eq!(repo.refused("scm.fetch", input), "git_refused");
    assert_eq!(repo.fingerprint(), before);
}

#[test]
fn a_remote_that_is_gone_is_said_to_be_unreachable() {
    let Some(remote) = Remote::new() else { return };
    let repo = &remote.repo;
    let not_a_repository = tempfile::tempdir().unwrap();
    let url = not_a_repository.path().to_str().unwrap();
    repo.git(&["remote", "set-url", "origin", url]);
    assert_eq!(
        repo.refused("scm.fetch", json!({"remote": "origin", "url": url})),
        "remote_unreachable"
    );
}

#[test]
fn the_remote_to_push_to_is_the_one_git_would_use() {
    let Some(remote) = Remote::new() else { return };
    let repo = &remote.repo;
    let fork = tempfile::tempdir().unwrap();
    git(fork.path(), &["init", "-q", "--bare"]);
    repo.git(&["remote", "add", "fork", fork.path().to_str().unwrap()]);
    let chosen = |input: Value| repo.ok("scm.push_preview", input)["remote"].clone();
    assert_eq!(chosen(json!({})), "origin");
    repo.git(&["config", "remote.pushDefault", "fork"]);
    assert_eq!(chosen(json!({})), "fork");
    assert_eq!(chosen(json!({"remote": "origin"})), "origin");
    repo.git(&["switch", "-q", "--detach"]);
    assert_eq!(repo.refused("scm.push_preview", json!({})), "detached_head");
    assert_eq!(
        repo.refused("scm.push_preview", json!({"branch": "x"})),
        "branch_not_found"
    );
}
