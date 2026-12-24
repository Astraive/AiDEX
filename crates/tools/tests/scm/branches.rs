//! `scm.branches`, `scm.switch`, and `scm.create_branch`.

use super::*;

fn head(repo: &Repo) -> String {
    repo.git(&["rev-parse", "--abbrev-ref", "HEAD"])
        .trim()
        .to_owned()
}

#[test]
fn branches_are_listed_with_what_they_follow() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
        return;
    };
    repo.git(&[
        "remote",
        "add",
        "origin",
        "https://user:pw@git.example/x.git",
    ]);
    repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    repo.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);
    repo.git(&["switch", "-qc", "topic", "--track", "origin/main"]);
    repo.write("a.txt", "b\n");
    repo.git(&["commit", "-qam", "Work on it"]);
    let list = repo.ok("scm.branches", json!({}));
    assert_eq!(
        (&list["current"], &list["total"]),
        (&json!("topic"), &json!(2))
    );
    let branch = |list: &Value, name: &str| {
        let branches = list["branches"].as_array().unwrap();
        branches
            .iter()
            .find(|it| it["name"] == name)
            .unwrap()
            .clone()
    };
    let topic = branch(&list, "topic");
    assert_eq!(
        (&topic["current"], &topic["ahead"]),
        (&json!(true), &json!(1))
    );
    assert_eq!(
        (&topic["upstream"], &topic["subject"]),
        (&json!("origin/main"), &json!("Work on it"))
    );
    assert_eq!(branch(&list, "main")["upstream"], Value::Null);
    assert_eq!(list["default_base"], "origin/main");
    assert_eq!(
        list["remotes"],
        json!([{
            "name": "origin",
            "fetch_url": "https://git.example/x.git",
            "push_url": "https://git.example/x.git",
        }])
    );
    let all = repo.ok("scm.branches", json!({"remote": true}));
    assert_eq!(all["total"], 3);
    assert_eq!(branch(&all, "origin/main")["remote"], true);
}

#[test]
fn switching_needs_a_clean_working_tree() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
        return;
    };
    repo.git(&["switch", "-qc", "other"]);
    repo.write("only-here.txt", "x\n");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-qm", "other"]);
    repo.git(&["switch", "-q", "main"]);
    let input = json!({"branch": "other"});
    repo.write("a.txt", "dirty\n");
    let before = repo.fingerprint();
    assert_eq!(
        repo.refused("scm.switch", repo.now(input.clone())),
        "uncommitted_changes"
    );
    repo.git(&["add", "a.txt"]);
    assert_eq!(
        repo.refused("scm.switch", repo.now(input.clone())),
        "uncommitted_changes"
    );
    repo.git(&["reset", "-q", "a.txt"]);
    assert_eq!(repo.fingerprint(), before);
    repo.write("a.txt", "a\n");
    // Untracked files come along unless the branch has a file there.
    repo.write("only-here.txt", "mine\n");
    assert_eq!(
        repo.refused("scm.switch", repo.now(input.clone())),
        "would_overwrite"
    );
    assert_eq!(
        (head(&repo).as_str(), repo.0.read("only-here.txt").as_str()),
        ("main", "mine\n")
    );
    std::fs::rename(
        repo.path().join("only-here.txt"),
        repo.path().join("notes.txt"),
    )
    .unwrap();
    let done = repo.ok("scm.switch", repo.now(input));
    assert_eq!(
        (&done["previous"], &done["state"]["branch"]),
        (&json!("main"), &json!("other"))
    );
    assert_eq!(done["state"], repo.state());
    assert_eq!(repo.0.read("notes.txt"), "mine\n");
}

#[test]
fn switching_never_leaves_a_branch_by_surprise() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
        return;
    };
    let commit = repo.git(&["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(&["tag", "v1"]);
    repo.git(&["update-ref", "refs/remotes/origin/far", "HEAD"]);
    for name in [commit.as_str(), "v1", "far", "origin/far"] {
        assert_eq!(
            repo.refused("scm.switch", repo.now(json!({ "branch": name }))),
            "branch_not_found",
            "{name}"
        );
    }
    assert_eq!(
        repo.refused("scm.switch", repo.now(json!({"branch": "-"}))),
        "invalid_input"
    );
    assert_eq!(head(&repo), "main");

    // Commits made without a branch would be out of sight after switching.
    repo.git(&["switch", "-q", "--detach"]);
    repo.git(&["commit", "-q", "--allow-empty", "-m", "loose"]);
    let back = json!({"branch": "main"});
    assert_eq!(
        repo.refused("scm.switch", repo.now(back.clone())),
        "commits_without_branch"
    );
    repo.ok("scm.create_branch", repo.now(json!({"name": "kept"})));
    assert_eq!(head(&repo), "kept");
    repo.ok("scm.switch", repo.now(back));
}

#[test]
fn switching_waits_for_an_unfinished_merge() {
    let Some(repo) = Repo::new(&[("f.txt", "base\n")]) else {
        return;
    };
    conflict(&repo);
    let switch = || repo.refused("scm.switch", repo.now(json!({"branch": "other"})));
    let create = || repo.refused("scm.create_branch", repo.now(json!({"name": "new"})));
    let before = repo.fingerprint();
    assert_eq!(
        (switch(), create()),
        ("operation_in_progress", "operation_in_progress")
    );
    // Files can have conflicts without a merge, as after `git stash pop`.
    std::fs::remove_file(repo.path().join(".git/MERGE_HEAD")).unwrap();
    assert_eq!((switch(), create()), ("conflicted", "conflicted"));
    assert_eq!(repo.fingerprint(), before);
    let input = json!({"name": "new", "switch": false});
    repo.ok("scm.create_branch", repo.now(input));
    assert_eq!(head(&repo), "main");
}

#[test]
fn switching_keeps_files_that_are_ignored() {
    let ignored = ".env\nbuild/\ncache/\n";
    let Some(repo) = Repo::new(&[(".gitignore", ignored)]) else {
        return;
    };
    repo.git(&["switch", "-qc", "other"]);
    for theirs in [".env", "build/out.txt", "cache"] {
        repo.write(theirs, "theirs\n");
        repo.git(&["add", "--force", theirs]);
    }
    repo.git(&["commit", "-qm", "other"]);
    repo.git(&["switch", "-q", "main"]);
    let before = repo.fingerprint();
    for mine in [".env", "build/out.txt", "cache/entry"] {
        repo.write(mine, "mine\n");
        // Status does not list the file, so the refusal has to name it.
        let error = repo
            .call("scm.switch", repo.now(json!({"branch": "other"})))
            .unwrap_err();
        assert_eq!(error.reason(), "would_overwrite", "{mine}");
        let named = mine.trim_end_matches("/entry");
        assert!(error.to_string().contains(&format!("`{named}`")), "{error}");
        let input = json!({"name": "new", "start": "other"});
        assert_eq!(
            repo.refused("scm.create_branch", repo.now(input)),
            "would_overwrite"
        );
        assert_eq!(repo.0.read(mine), "mine\n");
        assert_eq!(repo.fingerprint(), before);
        std::fs::remove_file(repo.path().join(mine)).unwrap();
    }
    repo.ok("scm.switch", repo.now(json!({"branch": "other"})));
    assert_eq!(repo.0.read(".env").trim_end(), "theirs");
}

#[test]
fn a_branch_of_another_working_tree_stays_there() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
        return;
    };
    let place = tempfile::tempdir().unwrap();
    let tree = place.path().join("tree");
    let tree = tree.to_str().unwrap();
    repo.git(&["worktree", "add", "-q", "-b", "other", tree]);
    assert_eq!(
        repo.refused("scm.switch", repo.now(json!({"branch": "other"}))),
        "branch_in_use"
    );
    assert_eq!(head(&repo), "main");
}

#[test]
fn branch_names_can_end_in_letters_of_any_script() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
        return;
    };
    for name in ["menü", "修正/一", "neu🎉", "語\u{3000}"] {
        repo.ok("scm.create_branch", repo.now(json!({ "name": name })));
        assert_eq!(repo.state()["branch"], name);
        repo.ok("scm.switch", repo.now(json!({"branch": "main"})));
        repo.ok("scm.switch", repo.now(json!({ "branch": name })));
        assert_eq!(repo.state()["branch"], name);
        let target = json!({"kind": "branch", "base": name});
        let diff = repo.ok("scm.diff", json!({ "target": target }));
        assert_eq!(diff["base_name"], name);
    }
}

#[test]
fn a_new_branch_takes_the_changes_along() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
        return;
    };
    repo.write("a.txt", "b\n");
    repo.git(&["add", "a.txt"]);
    let done = repo.ok("scm.create_branch", repo.now(json!({"name": "neu/größe"})));
    assert_eq!(done["state"]["branch"], "neu/größe");
    assert_eq!(repo.git(&["diff", "--cached", "--name-only"]), "a.txt\n");
    assert_eq!(
        repo.refused("scm.create_branch", repo.now(json!({"name": "main"}))),
        "branch_exists"
    );
    // Git keeps branches as files, so `main` cannot be a folder as well.
    for switch in [true, false] {
        let input = json!({"name": "main/more", "switch": switch});
        assert_eq!(
            repo.refused("scm.create_branch", repo.now(input)),
            "branch_exists"
        );
    }
    // Another start replaces files, so there it is like switching.
    repo.git(&["branch", "old", "main"]);
    repo.git(&["commit", "-qm", "b"]);
    repo.write("a.txt", "c\n");
    let input = json!({"name": "from-old", "start": "old"});
    assert_eq!(
        repo.refused("scm.create_branch", repo.now(input)),
        "uncommitted_changes"
    );
    let done = repo.ok(
        "scm.create_branch",
        repo.now(json!({"name": "from-old", "start": "old", "switch": false})),
    );
    assert_eq!(done["state"]["branch"], "neu/größe");
    assert_eq!(done["oid"], json!(repo.git(&["rev-parse", "old"]).trim()));
    assert_eq!(
        repo.refused(
            "scm.create_branch",
            repo.now(json!({"name": "x", "start": "nope"}))
        ),
        "revision_not_found"
    );
}

#[test]
fn a_new_branch_follows_only_its_namesake() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
        return;
    };
    repo.git(&["remote", "add", "origin", "https://git.example/x.git"]);
    repo.git(&["update-ref", "refs/remotes/origin/topic", "HEAD"]);
    repo.git(&["config", "branch.autoSetupMerge", "always"]);
    let upstream = |name: &str| {
        repo.git(&[
            "for-each-ref",
            "--format=%(upstream:short)",
            &format!("refs/heads/{name}"),
        ])
        .trim()
        .to_owned()
    };
    for (name, expected) in [("topic", "origin/topic"), ("fix", "")] {
        let input = json!({"name": name, "start": "origin/topic"});
        repo.ok("scm.create_branch", repo.now(input));
        assert_eq!(
            (head(&repo).as_str(), upstream(name).as_str()),
            (name, expected)
        );
    }
}

#[test]
fn a_branch_can_be_named_whatever_git_lets_it_be_called() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
        return;
    };
    repo.git(&["remote", "add", "origin", "https://git.example/x.git"]);
    let first = repo.git(&["rev-parse", "HEAD"]).trim().to_owned();
    repo.write("a.txt", "b\n");
    repo.git(&["commit", "-qam", "b"]);
    for name in [
        "feature/#12-login",
        "fix+more",
        "größe",
        "a=b",
        "user's",
        "x,y",
        "a&b",
    ] {
        let there = format!("refs/remotes/origin/{name}");
        repo.git(&["update-ref", &there, &first]);
        let remote = format!("origin/{name}");
        let input = json!({"name": name, "start": remote, "switch": false});
        let made = repo.ok("scm.create_branch", repo.now(input));
        assert_eq!(made["oid"], first, "{name}");
        let list = repo.ok("scm.branches", json!({}));
        let branches = list["branches"].as_array().unwrap();
        let own = branches.iter().find(|it| it["name"] == name).unwrap();
        assert_eq!(own["upstream"], remote);
        for base in [name, &remote] {
            let target = json!({"kind": "branch", "base": base});
            let diff = repo.ok("scm.diff", json!({ "target": target }));
            assert_eq!(
                (&diff["base_name"], &diff["base"]),
                (&json!(base), &json!(first))
            );
            assert!(
                repo.file(target, "a.txt")["text"]
                    .as_str()
                    .unwrap()
                    .ends_with("+b\n")
            );
        }
    }
    for odd in [
        "--all",
        "a b",
        "a..b",
        "HEAD:a.txt",
        "a\nb",
        "^HEAD",
        "^main",
    ] {
        let input = json!({"name": "x", "start": odd});
        assert_eq!(
            repo.refused("scm.create_branch", repo.now(input)),
            "invalid_input",
            "{odd:?}"
        );
        for target in [
            json!({"kind": "commit", "rev": odd}),
            json!({"kind": "branch", "base": odd}),
        ] {
            let input = json!({ "target": target });
            assert_eq!(repo.refused("scm.diff", input), "invalid_input", "{odd:?}");
        }
    }
}

#[test]
fn a_name_means_the_branch_and_not_a_tag_with_the_same_name() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
        return;
    };
    let tagged = repo.git(&["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(&["tag", "release"]);
    repo.git(&["tag", "v1"]);
    repo.write("a.txt", "b\n");
    repo.git(&["commit", "-qam", "b"]);
    let branch = repo.git(&["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(&["branch", "release"]);
    // A branch can even be named like a commit. The id is still the commit.
    repo.git(&["update-ref", &format!("refs/heads/{tagged}"), &branch]);
    repo.git(&["commit", "-q", "--allow-empty", "-m", "c"]);
    let start = |start: &str| {
        let input = json!({"name": format!("from-{start}"), "start": start, "switch": false});
        repo.ok("scm.create_branch", repo.now(input))["oid"].clone()
    };
    assert_eq!(start("release"), branch);
    assert_eq!(start("refs/tags/release"), tagged);
    assert_eq!(start("v1"), tagged);
    assert_eq!(start(&tagged), tagged);
    let base = |base: &str| {
        let target = json!({"kind": "branch", "base": base});
        repo.ok("scm.diff", json!({ "target": target }))["base"].clone()
    };
    assert_eq!(
        (base("release"), base("v1")),
        (json!(branch), json!(tagged))
    );
}
