//! `scm.stage` and `scm.unstage`.

use super::*;

const UNSTAGED: &str = "unstaged";
const STAGED: &str = "staged";

/// Stage or unstage some hunks of `path`.
fn hunks(repo: &Repo, tool: &str, path: &str, indices: &[u32]) -> Result<Value, ToolError> {
    let kind = if tool == "scm.stage" {
        UNSTAGED
    } else {
        STAGED
    };
    let patch = repo.file(json!({ "kind": kind }), path);
    let selection = json!({"path": path, "digest": patch["digest"], "indices": indices});
    repo.call(tool, repo.now(json!({ "hunks": selection })))
}

#[test]
fn files_folders_and_everything_can_be_staged_and_unstaged() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n"), ("dir/b.txt", "b\n"), ("dir/c.txt", "c\n")])
    else {
        return;
    };
    repo.write("a.txt", "a2\n");
    repo.write("dir/b.txt", "b2\n");
    std::fs::remove_file(repo.path().join("dir/c.txt")).unwrap();
    repo.write("dir/new.txt", "n\n");
    let staged = || repo.git(&["diff", "--cached", "--name-only"]);
    let before = repo.state();
    let answer = repo.ok("scm.stage", repo.now(json!({"paths": ["dir"]})));
    assert_eq!(staged(), "dir/b.txt\ndir/c.txt\ndir/new.txt\n");
    assert_eq!(answer["state"], repo.state());
    assert_ne!(answer["state"], before);
    repo.ok(
        "scm.unstage",
        repo.now(json!({"paths": ["dir/c.txt", "dir/new.txt"]})),
    );
    assert_eq!(staged(), "dir/b.txt\n");
    repo.ok("scm.stage", repo.now(json!({"all": true})));
    assert_eq!(staged().lines().count(), 4);
    repo.ok("scm.unstage", repo.now(json!({"all": true})));
    assert_eq!((staged(), repo.state()), (String::new(), before));
    assert_eq!(repo.0.read("a.txt"), "a2\n");
    assert!(!repo.path().join("dir/c.txt").exists());

    for input in [json!({"paths": ["missing.txt"]}), json!({"paths": ["di"]})] {
        assert_eq!(repo.refused("scm.stage", repo.now(input)), "no_changes");
    }
    assert_eq!(
        repo.refused("scm.unstage", repo.now(json!({"all": true}))),
        "no_changes"
    );
    for input in [
        json!({}),
        json!({"all": true, "paths": ["a.txt"]}),
        json!({"paths": ["../a.txt"]}),
    ] {
        let reason = repo.refused("scm.stage", repo.now(input));
        assert_eq!(reason, "invalid_input");
    }
}

#[test]
fn a_rename_is_unstaged_as_a_whole() {
    let Some(repo) = Repo::new(&[("old.txt", &lines(10))]) else {
        return;
    };
    repo.git(&["mv", "old.txt", "new.txt"]);
    repo.ok("scm.unstage", repo.now(json!({"paths": ["new.txt"]})));
    assert_eq!(repo.git(&["diff", "--cached", "--name-only"]), "");
    assert_eq!(repo.status()["staged"], 0);
}

#[test]
fn unstaging_works_before_the_first_commit() {
    let Some(repo) = Repo::empty() else { return };
    repo.git(&["init", "-q", "-b", "main"]);
    repo.write("a.txt", "a\n");
    repo.write("b.txt", "b\n");
    repo.ok("scm.stage", repo.now(json!({"all": true})));
    repo.ok("scm.unstage", repo.now(json!({"paths": ["a.txt"]})));
    assert_eq!(repo.git(&["ls-files"]), "b.txt\n");
    repo.ok("scm.unstage", repo.now(json!({"all": true})));
    assert_eq!(repo.git(&["ls-files"]), "");
}

#[test]
fn chosen_hunks_are_staged_and_the_rest_stays() {
    let original = lines(60);
    let Some(repo) = Repo::new(&[("f.txt", &original)]) else {
        return;
    };
    let edited = original
        .replace("line 2\n", "line 2\nadded 2a\nadded 2b\n")
        .replace("line 20\n", "")
        .replace("line 40\n", "LINE 40\n")
        .replace("line 60\n", "line 60\nlast");
    repo.write("f.txt", &edited);
    let patch = repo.file(json!({ "kind": UNSTAGED }), "f.txt");
    assert_eq!(patch["hunks"].as_array().unwrap().len(), 4);
    assert_eq!(patch["hunks"][1]["old_start"], 17);

    hunks(&repo, "scm.stage", "f.txt", &[1, 3]).unwrap();
    let expected = original
        .replace("line 20\n", "")
        .replace("line 60\n", "line 60\nlast");
    assert_eq!(repo.staged("f.txt"), expected);
    assert_eq!(repo.0.read("f.txt"), edited);

    hunks(&repo, "scm.stage", "f.txt", &[0, 1]).unwrap();
    assert_eq!(repo.staged("f.txt"), edited);
    // Taking hunks back out puts the committed lines there again.
    hunks(&repo, "scm.unstage", "f.txt", &[0, 2]).unwrap();
    assert_eq!(repo.staged("f.txt"), expected);
    assert_eq!(repo.0.read("f.txt"), edited);
    hunks(&repo, "scm.unstage", "f.txt", &[0, 1]).unwrap();
    assert_eq!(repo.staged("f.txt"), original);
}

#[test]
fn hunks_keep_windows_line_ends_and_trailing_spaces() {
    let original = lines(30).replace('\n', "\r\n");
    let Some(repo) = Repo::new(&[("f.txt", &original)]) else {
        return;
    };
    let edited = original
        .replace("line 3\r\n", "line 3  \r\n")
        .replace("line 25\r\n", "line 25\n");
    repo.write("f.txt", &edited);
    hunks(&repo, "scm.stage", "f.txt", &[0]).unwrap();
    assert_eq!(
        repo.staged("f.txt"),
        original.replace("line 3\r\n", "line 3  \r\n")
    );
}

#[test]
fn hunks_of_another_patch_are_refused() {
    let Some(repo) = Repo::new(&[("f.txt", &lines(40))]) else {
        return;
    };
    repo.write(
        "f.txt",
        lines(40).replace("line 5\n", "").replace("line 35\n", ""),
    );
    let digest = repo.file(json!({ "kind": UNSTAGED }), "f.txt")["digest"].clone();
    let select = |digest: &Value, indices: Value| {
        repo.now(json!({"hunks": {"path": "f.txt", "digest": digest, "indices": indices}}))
    };
    for indices in [json!([]), json!([1, 0]), json!([0, 0]), json!([7])] {
        let reason = repo.refused("scm.stage", select(&digest, indices));
        assert_eq!(reason, "invalid_input");
    }
    repo.write(
        "f.txt",
        lines(40).replace("line 6\n", "").replace("line 35\n", ""),
    );
    let before = repo.fingerprint();
    assert_eq!(
        repo.refused("scm.stage", select(&digest, json!([0]))),
        "stale"
    );
    assert_eq!(repo.fingerprint(), before);
    // A new file is staged as a whole.
    repo.write("new.txt", "n\n");
    let error = hunks(&repo, "scm.stage", "new.txt", &[0]).unwrap_err();
    assert_eq!(error.reason(), "hunks_not_selectable");
}

#[test]
fn a_conflicted_file_is_staged_only_as_resolved() {
    let Some(repo) = Repo::new(&[("f.txt", "base\n"), ("o.txt", "o\n")]) else {
        return;
    };
    conflict(&repo);
    let before = repo.fingerprint();
    for input in [json!({"paths": ["f.txt"]}), json!({"all": true})] {
        assert_eq!(repo.refused("scm.stage", repo.now(input)), "conflicted");
    }
    assert_eq!(
        repo.refused("scm.unstage", repo.now(json!({"all": true}))),
        "conflicted"
    );
    assert_eq!(repo.fingerprint(), before);
    repo.write("f.txt", "both\n");
    repo.ok(
        "scm.stage",
        repo.now(json!({"paths": ["f.txt"], "mark_resolved": true})),
    );
    assert_eq!(repo.status()["conflicted"], 0);
    assert_eq!(repo.status()["operation"], "merge");
    // Unstaging everything is not the reset that ends a merge.
    repo.ok("scm.unstage", repo.now(json!({"all": true})));
    assert_eq!(repo.status()["operation"], "merge");
}

#[test]
fn a_stale_state_changes_nothing() {
    let Some(repo) = Repo::new(&[("a.txt", &lines(5)), ("b.txt", "b\n")]) else {
        return;
    };
    repo.git(&["branch", "other"]);
    repo.write("a.txt", lines(6));
    let seen = repo.state();
    let digest = repo.file(json!({ "kind": UNSTAGED }), "a.txt")["digest"].clone();
    // Someone else stages a file, or commits, or switches.
    repo.write("b.txt", "b2\n");
    repo.git(&["add", "b.txt"]);
    let check = |seen: &Value| {
        let before = repo.fingerprint();
        for (tool, mut input) in [
            ("scm.stage", json!({"paths": ["a.txt"]})),
            ("scm.stage", json!({"all": true})),
            (
                "scm.stage",
                json!({"hunks": {"path": "a.txt", "digest": digest, "indices": [0]}}),
            ),
            ("scm.unstage", json!({"all": true})),
            ("scm.commit", json!({"message": "mine"})),
            ("scm.switch", json!({"branch": "other"})),
            ("scm.create_branch", json!({"name": "fresh"})),
        ] {
            input["expected"] = seen.clone();
            assert_eq!(repo.refused(tool, input), "stale", "{tool}");
            assert_eq!(repo.fingerprint(), before, "{tool}");
        }
    };
    check(&seen);
    repo.git(&["commit", "-qm", "theirs"]);
    check(&seen);
    let seen = repo.state();
    repo.git(&["switch", "-qc", "third"]);
    check(&seen);
}
