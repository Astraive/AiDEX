//! `scm.status`, `scm.diff`, and `scm.diff_file`.

use super::*;

#[test]
fn status_tells_staged_unstaged_and_untracked_changes_apart() {
    let Some(repo) = Repo::new(&[
        ("a.txt", "a\n"),
        ("b.txt", "b\n"),
        ("old name.txt", "x\ny\n"),
    ]) else {
        return;
    };
    let clean = repo.status();
    assert_eq!(clean["entries"], json!([]));
    assert_eq!(clean["state"]["branch"], "main");
    assert_eq!(clean["operation"], Value::Null);

    repo.write("a.txt", "a2\n");
    repo.git(&["add", "a.txt"]);
    repo.write("a.txt", "a3\n");
    repo.git(&["mv", "old name.txt", "neu ä.txt"]);
    repo.write("folder/one.txt", "1\n");
    repo.write("folder/two.txt", "2\n");
    let status = repo.status();
    let entries = &status["entries"];
    assert_eq!(names(entries), ["a.txt", "neu ä.txt", "folder"]);
    let edited = find(entries, "a.txt");
    assert_eq!(
        (&edited["index"], &edited["worktree"]),
        (&json!("M"), &json!("M"))
    );
    let renamed = find(entries, "neu ä.txt");
    assert_eq!(renamed["kind"], "renamed");
    assert_eq!(renamed["orig_path"], "old name.txt");
    assert_eq!(
        (
            &status["staged"],
            &status["unstaged"],
            &status["conflicted"]
        ),
        (&json!(2), &json!(2), &json!(0))
    );
    assert_ne!(
        status["state"]["index_digest"],
        clean["state"]["index_digest"]
    );
}

#[test]
fn unstaged_and_staged_changes_are_separate_diffs() {
    let Some(repo) = Repo::new(&[("a.txt", "one\ntwo\n")]) else {
        return;
    };
    repo.write("a.txt", "one\nTWO\n");
    repo.git(&["add", "a.txt"]);
    repo.write("a.txt", "one\nTWO\nthree\n");
    repo.write("new/file.txt", "1\n2\n");
    let unstaged = repo.ok("scm.diff", json!({"target": {"kind": "unstaged"}}));
    assert_eq!(names(&unstaged["files"]), ["a.txt", "new/file.txt"]);
    let edited = find(&unstaged["files"], "a.txt");
    assert_eq!(
        (&edited["additions"], &edited["deletions"]),
        (&json!(1), &json!(0))
    );
    let new = find(&unstaged["files"], "new/file.txt");
    assert_eq!(
        (&new["kind"], &new["additions"]),
        (&json!("untracked"), &json!(2))
    );
    let patch = repo.file(json!({"kind": "unstaged"}), "new/file.txt");
    let text = patch["text"].as_str().unwrap();
    assert!(
        text.ends_with("+++ b/new/file.txt\n@@ -0,0 +1,2 @@\n+1\n+2\n"),
        "{text}"
    );

    let staged = repo.ok("scm.diff", json!({"target": {"kind": "staged"}}));
    assert_eq!(names(&staged["files"]), ["a.txt"]);
    let patch = repo.file(json!({"kind": "staged"}), "a.txt");
    let text = patch["text"].as_str().unwrap();
    assert!(
        text.contains("-two\n+TWO\n") && !text.contains("three"),
        "{text}"
    );
    assert_eq!(
        (&patch["additions"], &patch["deletions"]),
        (&json!(1), &json!(1))
    );
    // A file without changes there has nothing to show.
    assert_eq!(
        repo.refused(
            "scm.diff_file",
            json!({"target": {"kind": "staged"}, "path": "new/file.txt"})
        ),
        "stale"
    );
}

#[test]
fn file_names_can_end_in_letters_of_any_script() {
    let Some(repo) = Repo::new(&[("メモ", "a\n")]) else {
        return;
    };
    repo.write("メモ", "b\n");
    repo.write("Menü neu", "c\n");
    repo.write("語/🎉", "d\n");
    for (path, added) in [("メモ", "+b\n"), ("Menü neu", "+c\n"), ("語/🎉", "+d\n")] {
        let patch = repo.file(json!({"kind": "unstaged"}), path);
        assert!(patch["text"].as_str().unwrap().ends_with(added), "{patch}");
        repo.ok("scm.stage", repo.now(json!({ "paths": [path] })));
        let staged = repo.file(json!({"kind": "staged"}), path);
        assert!(
            staged["text"].as_str().unwrap().ends_with(added),
            "{staged}"
        );
    }
}

#[test]
fn a_branch_is_compared_with_where_it_left_its_base() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
        return;
    };
    repo.git(&["switch", "-qc", "topic"]);
    repo.write("topic.txt", "t\n");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-qm", "topic work"]);
    repo.git(&["switch", "-q", "main"]);
    repo.write("later.txt", "l\n");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-qm", "later on main"]);
    repo.git(&["switch", "-q", "topic"]);
    let diff = repo.ok("scm.diff", json!({"target": {"kind": "branch"}}));
    assert_eq!(names(&diff["files"]), ["topic.txt"]);
    assert_eq!(diff["base_name"], "main");
    let explicit = json!({"target": {"kind": "branch", "base": "main"}});
    assert_eq!(repo.ok("scm.diff", explicit)["digest"], diff["digest"]);
    assert_eq!(
        repo.refused(
            "scm.diff",
            json!({"target": {"kind": "branch", "base": "nowhere"}})
        ),
        "revision_not_found"
    );
    repo.git(&["switch", "-q", "main"]);
    assert_eq!(
        repo.refused("scm.diff", json!({"target": {"kind": "branch"}})),
        "no_base"
    );
}

#[test]
fn a_commit_is_compared_with_its_parent_and_the_first_one_with_nothing() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n"), ("b.txt", "b\n")]) else {
        return;
    };
    repo.write("a.txt", "a\nmore\n");
    repo.git(&["commit", "-qam", "second"]);
    let last = repo.ok(
        "scm.diff",
        json!({"target": {"kind": "commit", "rev": "HEAD"}}),
    );
    assert_eq!(names(&last["files"]), ["a.txt"]);
    let first = json!({"kind": "commit", "rev": "HEAD~1"});
    let listed = repo.ok("scm.diff", json!({"target": first.clone()}));
    assert_eq!(names(&listed["files"]), ["a.txt", "b.txt"]);
    assert_eq!(find(&listed["files"], "b.txt")["kind"], "added");
    let patch = repo.file(first, "b.txt");
    assert!(patch["text"].as_str().unwrap().contains("new file mode"));
    // Only changes that go through the index can be staged in parts.
    assert_eq!(patch["hunks"], json!([]));
    for rev in ["--output=x", "HEAD..main", "HEAD:a.txt"] {
        assert_eq!(
            repo.refused(
                "scm.diff",
                json!({"target": {"kind": "commit", "rev": rev}})
            ),
            "invalid_input",
            "{rev}"
        );
    }
}

#[test]
fn renames_binaries_and_submodules_are_marked() {
    let Some(library) = Repo::new(&[("lib.txt", "1\n")]) else {
        return;
    };
    let repo = Repo::new(&[("old.txt", &lines(20)), ("gone.txt", "g\n")]).unwrap();
    add_submodule(&repo, library.path());
    std::fs::rename(repo.path().join("old.txt"), repo.path().join("new.txt")).unwrap();
    repo.write("new.txt", format!("{}more\n", lines(20)));
    repo.write("data.bin", b"\0\x01\x02");
    std::fs::remove_file(repo.path().join("gone.txt")).unwrap();
    let module = repo.path().join("lib");
    git(&module, &["config", "user.name", "AiDEX Test"]);
    git(&module, &["config", "user.email", "test@example.invalid"]);
    git(
        &module,
        &["commit", "-q", "--allow-empty", "-m", "moved on"],
    );
    assert_eq!(find(&repo.status()["entries"], "lib")["submodule"], true);
    repo.git(&["add", "-A"]);

    let staged = json!({"kind": "staged"});
    let files = repo.ok("scm.diff", json!({"target": staged.clone()}))["files"].clone();
    let renamed = find(&files, "new.txt");
    assert_eq!(
        (
            &renamed["kind"],
            &renamed["orig_path"],
            &renamed["additions"]
        ),
        (&json!("renamed"), &json!("old.txt"), &json!(1))
    );
    let binary = find(&files, "data.bin");
    assert_eq!(
        (&binary["binary"], &binary["additions"]),
        (&json!(true), &Value::Null)
    );
    assert_eq!(find(&files, "gone.txt")["kind"], "deleted");
    assert_eq!(find(&files, "lib")["submodule"], true);
    // Counts belong to their files, whatever comes before them.
    assert_eq!(find(&files, "gone.txt")["deletions"], 1);

    let patch = repo.ok(
        "scm.diff_file",
        json!({"target": staged.clone(), "path": "new.txt", "orig_path": "old.txt"}),
    );
    let text = patch["text"].as_str().unwrap();
    assert!(
        text.contains("rename from old.txt") && text.contains("+more"),
        "{text}"
    );
    assert_eq!(patch["hunks"], json!([]));
    let patch = repo.file(staged.clone(), "data.bin");
    assert_eq!(
        (&patch["binary"], &patch["hunks"]),
        (&json!(true), &json!([]))
    );
    assert_eq!(
        (&patch["additions"], &patch["deletions"]),
        (&Value::Null, &Value::Null)
    );
    let patch = repo.file(staged, "lib");
    assert!(
        patch["text"]
            .as_str()
            .unwrap()
            .contains("+Subproject commit")
    );
    assert_eq!(patch["hunks"], json!([]));
}

#[test]
fn a_conflicted_file_is_listed_once_with_its_markers() {
    let Some(repo) = Repo::new(&[("f.txt", "base\n"), ("other.txt", "o\n")]) else {
        return;
    };
    conflict(&repo);
    repo.write("other.txt", "changed\n");
    let status = repo.status();
    assert_eq!(status["operation"], "merge");
    assert_eq!(status["conflicted"], 1);
    assert_eq!(find(&status["entries"], "f.txt")["kind"], "unmerged");
    let unstaged = json!({"kind": "unstaged"});
    let files = repo.ok("scm.diff", json!({"target": unstaged.clone()}))["files"].clone();
    assert_eq!(names(&files), ["f.txt", "other.txt"]);
    assert_eq!(find(&files, "f.txt")["kind"], "conflicted");
    assert_eq!(find(&files, "other.txt")["additions"], 1);
    let patch = repo.file(unstaged, "f.txt");
    assert!(patch["text"].as_str().unwrap().contains("<<<<<<<"));
    assert_eq!(patch["hunks"], json!([]));
    // It compares with both sides at once, so there is no one number of lines.
    assert_eq!(
        (&patch["additions"], &patch["deletions"]),
        (&Value::Null, &Value::Null)
    );
}

#[test]
fn a_long_list_of_files_comes_in_pages_of_one_state() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
        return;
    };
    for index in 0..1200 {
        repo.write(&format!("many/{index:04}.txt"), "x\n");
    }
    let target = json!({"kind": "unstaged"});
    let mut seen = Vec::new();
    let mut offset = json!(0);
    let mut digest = Value::Null;
    while !offset.is_null() {
        let page = repo.ok(
            "scm.diff",
            json!({"target": target, "offset": offset, "limit": 700, "digest": digest}),
        );
        assert_eq!(page["total"], 1200);
        seen.extend(names(&page["files"]).into_iter().map(str::to_owned));
        digest = page["digest"].clone();
        offset = page["next_offset"].clone();
    }
    assert_eq!(seen.len(), 1200);
    seen.dedup();
    assert_eq!((seen.len(), seen[1199].as_str()), (1200, "many/1199.txt"));
    repo.write("a.txt", "b\n");
    assert_eq!(
        repo.refused(
            "scm.diff",
            json!({"target": target, "offset": 700, "digest": digest})
        ),
        "stale"
    );
}

#[test]
fn a_large_patch_comes_in_parts_that_add_up_to_it() {
    let Some(repo) = Repo::new(&[("big.txt", &lines(60_000)), ("huge.txt", "h\n")]) else {
        return;
    };
    let edited: String = (1..=60_000)
        .map(|line| format!("LINE {line} ü\n"))
        .collect();
    repo.write("big.txt", edited);
    let expected = repo.git(&["diff", "--full-index", "big.txt"]);
    let mut text = String::new();
    let mut offset = json!(0);
    let mut digest = Value::Null;
    let mut parts = 0;
    while !offset.is_null() {
        let part = repo.ok(
            "scm.diff_file",
            json!({
                "target": {"kind": "unstaged"},
                "path": "big.txt",
                "offset": offset,
                "limit": 200_000,
                "digest": digest,
            }),
        );
        let piece = part["text"].as_str().unwrap();
        assert!(piece.len() <= 200_000 && piece.ends_with('\n'));
        assert_eq!(part["total_bytes"], expected.len());
        text.push_str(piece);
        digest = part["digest"].clone();
        offset = part["next_offset"].clone();
        parts += 1;
    }
    assert!(parts > 5 && text == expected);
    repo.write("big.txt", "small\n");
    assert_eq!(
        repo.refused(
            "scm.diff_file",
            json!({
                "target": {"kind": "unstaged"}, "path": "big.txt", "offset": 1, "digest": digest,
            })
        ),
        "stale"
    );
    // What is too large to show says so instead of showing a part as the whole.
    repo.write("huge.txt", "0123456789abcde\n".repeat(700_000));
    let huge = repo.file(json!({"kind": "unstaged"}), "huge.txt");
    assert_eq!(
        (&huge["too_large"], &huge["text"]),
        (&json!(true), &json!(""))
    );
    assert_eq!(huge["hunks"], json!([]));
}

#[test]
fn changes_of_spaces_can_be_left_out() {
    let Some(repo) = Repo::new(&[("a.txt", "one\ntwo\n"), ("b.txt", "b\n")]) else {
        return;
    };
    repo.write("a.txt", "  one\ntwo\n");
    repo.write("b.txt", "  b\nnew\n");
    let input = json!({"target": {"kind": "unstaged"}, "ignore_whitespace": true});
    let diff = repo.ok("scm.diff", input);
    assert_eq!(find(&diff["files"], "b.txt")["additions"], 1);
    let patch = repo.ok(
        "scm.diff_file",
        json!({"target": {"kind": "unstaged"}, "path": "b.txt", "ignore_whitespace": true}),
    );
    assert!(!patch["text"].as_str().unwrap().contains("-b\n"));
    assert_eq!(patch["hunks"], json!([]));
    assert_eq!(find(&diff["files"], "a.txt")["additions"], 0);
    let nothing = repo.ok(
        "scm.diff_file",
        json!({"target": {"kind": "unstaged"}, "path": "a.txt", "ignore_whitespace": true}),
    );
    assert_eq!(nothing["text"], "");
}

#[test]
fn a_new_repository_and_a_plain_folder_have_a_state_to_show() {
    let Some(repo) = Repo::empty() else { return };
    assert_eq!(repo.refused("scm.status", json!({})), "not_a_repository");
    repo.git(&["init", "-q", "-b", "main"]);
    repo.write("a.txt", "a\n");
    repo.git(&["add", "a.txt"]);
    let status = repo.status();
    assert_eq!(status["state"]["head"], Value::Null);
    assert_eq!(status["state"]["branch"], "main");
    let staged = repo.ok("scm.diff", json!({"target": {"kind": "staged"}}));
    assert_eq!(names(&staged["files"]), ["a.txt"]);
}

#[test]
fn untracked_links_show_their_target_and_never_what_it_holds() {
    let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
        return;
    };
    let (_dir, outside) = common::outside_dir();
    if !common::file_link(&outside.join("secret.txt"), &repo.path().join("link")) {
        return;
    }
    let patch = repo.file(json!({"kind": "unstaged"}), "link");
    let text = patch["text"].as_str().unwrap();
    assert!(
        text.contains("secret.txt") && !text.contains("+outside"),
        "{text}"
    );
    assert_eq!(
        repo.refused(
            "scm.diff_file",
            json!({"target": {"kind": "unstaged"}, "path": "../secret.txt"})
        ),
        "invalid_input"
    );
}
