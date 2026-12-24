//! Repositories whose configuration names programs or changes how git answers.

use super::*;

/// A program that leaves a file behind when it runs.
#[cfg(unix)]
fn trap(repo: &Repo, name: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let path = format!(".git/{name}");
    repo.write(&path, "#!/bin/sh\ntouch \"$(dirname \"$0\")/RAN\"\ncat\n");
    let path = repo.path().join(path);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_str().unwrap().to_owned()
}

#[cfg(unix)]
#[test]
fn reading_runs_no_program_of_the_repository() {
    let Some(repo) = Repo::new(&[
        ("a.txt", "one\ntwo\n"),
        (".gitattributes", "*.txt diff=x\n"),
    ]) else {
        return;
    };
    let program = trap(&repo, "trap");
    repo.write("a.txt", "one\n");
    let targets = [
        json!({"kind": "unstaged"}),
        json!({"kind": "commit", "rev": "HEAD"}),
    ];
    let read = || {
        let mut answers = vec![
            repo.status(),
            repo.ok("scm.branches", json!({"remote": true})),
        ];
        for target in &targets {
            answers.push(repo.ok("scm.diff", json!({ "target": target })));
            answers.push(repo.file(target.clone(), "a.txt"));
        }
        answers
    };
    let plain = read();
    for (key, value) in [
        ("core.fsmonitor", program.as_str()),
        ("core.pager", &program),
        ("core.editor", &program),
        ("core.sshCommand", &program),
        ("diff.external", &program),
        ("diff.x.command", &program),
        ("diff.x.textconv", &program),
        ("credential.helper", &program),
        ("alias.status", "!exit 1"),
        ("pager.diff", &program),
        // Settings that would make git answer in another form.
        ("color.ui", "always"),
        ("color.diff", "always"),
        ("core.quotePath", "true"),
        ("diff.noprefix", "true"),
        ("diff.mnemonicPrefix", "true"),
        ("diff.context", "0"),
        ("diff.interHunkContext", "9"),
        ("diff.renames", "false"),
        ("diff.relative", "true"),
        ("diff.wsErrorHighlight", "all"),
        ("diff.colorMoved", "zebra"),
        ("diff.suppressBlankEmpty", "true"),
        ("diff.submodule", "log"),
        ("diff.orderFile", ".git/HEAD"),
        ("status.showUntrackedFiles", "no"),
        ("status.short", "true"),
        ("status.branch", "false"),
        ("status.aheadBehind", "false"),
        ("log.showSignature", "true"),
    ] {
        repo.git(&["config", key, value]);
        assert_eq!(read(), plain, "{key}");
    }
    assert!(!repo.path().join(".git/RAN").exists());
}

#[cfg(unix)]
#[test]
fn a_filter_of_the_repository_is_not_run_without_a_sandbox() {
    let Some(repo) = Repo::new(&[("a.txt", "one\n"), (".gitattributes", "*.txt filter=x\n")])
    else {
        return;
    };
    let state = repo.state();
    let program = trap(&repo, "trap");
    repo.git(&["config", "filter.x.clean", &program]);
    repo.git(&["config", "filter.x.smudge", &program]);
    repo.write("a.txt", "two\n");
    for (tool, input) in [
        ("scm.status", json!({})),
        ("scm.diff", json!({"target": {"kind": "unstaged"}})),
        ("scm.stage", json!({"expected": state, "all": true})),
        ("scm.create_branch", json!({"expected": state, "name": "x"})),
    ] {
        assert_eq!(repo.refused(tool, input), "git_refused", "{tool}");
    }
    assert!(!repo.path().join(".git/RAN").exists());
}

#[cfg(unix)]
#[test]
fn a_transfer_runs_no_program_of_the_repository() {
    let Some(repo) = Repo::new(&[("a.txt", "one\n")]) else {
        return;
    };
    let remote = tempfile::tempdir().unwrap();
    git(remote.path(), &["init", "-q", "--bare"]);
    let url = remote.path().to_str().unwrap();
    repo.git(&["remote", "add", "origin", url]);
    let program = trap(&repo, "trap");
    let preview = repo.ok("scm.push_preview", json!({}));
    let push = json!({
        "branch": "main",
        "remote": "origin",
        "remote_branch": "main",
        "digest": preview["digest"],
    });
    let fetch = json!({"remote": "origin", "url": url});
    for (key, both) in [
        ("core.sshCommand", true),
        ("core.askPass", true),
        ("core.gitProxy", true),
        ("credential.helper", true),
        ("remote.origin.uploadpack", true),
        ("remote.origin.receivepack", true),
        ("remote.origin.vcs", true),
        ("core.alternateRefsCommand", false),
        ("fetch.bundleURI", false),
    ] {
        repo.git(&["config", key, &program]);
        assert_eq!(
            repo.refused("scm.fetch", fetch.clone()),
            "git_refused",
            "{key}"
        );
        if both {
            assert_eq!(
                repo.refused("scm.push", push.clone()),
                "git_refused",
                "{key}"
            );
        }
        repo.git(&["config", "--unset", key]);
    }
    // A hook would have to be trusted first, so it is left out and said to be.
    repo.write(".git/hooks/pre-push", "");
    std::fs::copy(
        repo.path().join(".git/trap"),
        repo.path().join(".git/hooks/pre-push"),
    )
    .unwrap();
    let preview = repo.ok("scm.push_preview", json!({}));
    assert_eq!(preview["skipped_hooks"], json!(["pre-push"]));
    repo.ok("scm.push", push);
    assert!(!repo.path().join(".git/RAN").exists());
    assert!(!repo.path().join(".git/hooks/RAN").exists());
}

/// The files below `folder`, sorted.
fn listing(folder: &Path) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    found.sort();
    found
}

#[test]
fn the_workspace_is_the_working_tree_whatever_the_repository_says() {
    let (_dir, outside) = common::outside_dir();
    let target = outside.to_str().unwrap();
    // In the repository's own file, in one it includes, and in the one of the worktree.
    let include = |repo: &Repo| {
        repo.git(&["config", "--file", ".git/more", "core.worktree", target]);
        repo.git(&["config", "include.path", "more"]);
    };
    let own = |repo: &Repo| {
        repo.git(&["config", "core.worktree", target]);
    };
    let per_worktree = |repo: &Repo| {
        repo.git(&["config", "extensions.worktreeConfig", "true"]);
        repo.git(&["config", "--worktree", "core.worktree", target]);
    };
    let places: [&dyn Fn(&Repo); 3] = [&own, &include, &per_worktree];
    for place in places {
        let Some(repo) = Repo::new(&[("a.txt", "a\n")]) else {
            return;
        };
        repo.git(&["switch", "-qc", "other"]);
        repo.write("folder/there.txt", "x\n");
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "-qm", "other"]);
        repo.git(&["switch", "-q", "main"]);
        repo.write("a.txt", "b\n");
        repo.write("new.txt", "n\n");
        place(&repo);

        assert_eq!(names(&repo.status()["entries"]), ["a.txt", "new.txt"]);
        let unstaged = json!({"kind": "unstaged"});
        let diff = repo.ok("scm.diff", json!({ "target": unstaged }));
        assert_eq!(names(&diff["files"]), ["a.txt", "new.txt"]);
        let patch = repo.file(unstaged, "a.txt");
        assert!(patch["text"].as_str().unwrap().ends_with("-a\n+b\n"));
        repo.ok("scm.stage", repo.now(json!({"all": true})));
        let staged = repo.ok("scm.diff", json!({"target": {"kind": "staged"}}));
        assert_eq!(names(&staged["files"]), ["a.txt", "new.txt"]);
        repo.ok("scm.commit", repo.now(json!({"message": "mine"})));

        repo.ok("scm.switch", repo.now(json!({"branch": "other"})));
        assert_eq!(repo.0.read("folder/there.txt").trim_end(), "x");
        assert!(!repo.path().join("new.txt").exists());
        let topic = json!({"name": "topic", "start": "main"});
        repo.ok("scm.create_branch", repo.now(topic));
        assert_eq!(repo.0.read("new.txt").trim_end(), "n");
        assert_eq!(listing(&outside), ["secret.txt"]);
    }
}
