//! `scm.fetch`, `scm.push_preview`, and `scm.push`, with a bare repository as remote.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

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
fn a_branch_named_in_any_script_is_pushed_and_fetched() {
    let Some(remote) = Remote::new() else { return };
    let repo = &remote.repo;
    for name in ["menü", "修正/一", "語\u{3000}"] {
        repo.git(&["switch", "-qc", name]);
        let oid = remote.commit(name);
        let preview = repo.ok("scm.push_preview", json!({}));
        assert_eq!(preview["remote_branch"], name);
        repo.ok("scm.push", as_previewed(&preview));
        assert_eq!(remote.at(name), oid);
    }
    git(remote.dir.path(), &["branch", "-q", "語", "main"]);
    let fetch = json!({"remote": "origin", "url": remote.url()});
    let fetched = repo.ok("scm.fetch", fetch);
    assert_eq!(fetched["updated"][0]["name"], "origin/語");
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

/// A web server: its address, and how many requests it had. `answer` gives the status with
/// further headers and the body for a request.
fn web_server(
    answer: impl Fn(&str) -> (String, Vec<u8>) + Send + 'static,
) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let requests = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&requests);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            count.fetch_add(1, Ordering::SeqCst);
            let mut stream = BufReader::new(stream.unwrap());
            let (mut request, mut length) = (String::new(), 0);
            while stream.read_line(&mut request).unwrap_or(0) > 2 {
                let last = request.lines().next_back().unwrap().to_lowercase();
                if let Some(value) = last.strip_prefix("content-length: ") {
                    length = value.parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            let _ = stream.read_exact(&mut body);
            request.push_str(&String::from_utf8_lossy(&body));
            let (head, body) = answer(&request);
            let stream = stream.get_mut();
            let _ = write!(
                stream,
                "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(&body);
        }
    });
    (url, requests)
}

fn not_found(_: &str) -> (String, Vec<u8>) {
    ("404 Not Found".into(), Vec::new())
}

/// `origin` at `url`, and the address the user is shown for it.
fn set_origin(repo: &Repo, url: &str) -> Value {
    repo.git(&["config", "remote.origin.url", url]);
    repo.ok("scm.branches", json!({}))["remotes"][0]["fetch_url"].clone()
}

#[test]
fn a_server_cannot_send_a_transfer_to_another_address() {
    let Some(remote) = Remote::new() else { return };
    let repo = &remote.repo;
    remote.commit("one");
    let (elsewhere, reached) = web_server(not_found);
    let (url, asked) = web_server(move |request| {
        let path = request.split(' ').nth(1).unwrap();
        let head = format!("301 Moved Permanently\r\nLocation: {elsewhere}{path}");
        (head, Vec::new())
    });
    let shown = set_origin(repo, &url);
    assert_eq!(
        repo.refused("scm.fetch", json!({"remote": "origin", "url": shown})),
        "unclear_destination"
    );
    let preview = repo.ok("scm.push_preview", json!({}));
    assert_eq!(
        repo.refused("scm.push", as_previewed(&preview)),
        "unclear_destination"
    );
    assert_eq!(asked.load(Ordering::SeqCst), 2);
    assert_eq!(reached.load(Ordering::SeqCst), 0);
}

#[test]
fn a_fetch_takes_no_pack_from_another_address() {
    /// A line of git's protocol.
    fn line(content: impl AsRef<[u8]>) -> Vec<u8> {
        let content = content.as_ref();
        let mut line = format!("{:04x}", content.len() + 4).into_bytes();
        line.extend(content);
        line
    }
    let Some(repo) = Repo::empty() else { return };
    repo.git(&["init", "-q", "-b", "main"]);
    let (elsewhere, reached) = web_server(not_found);
    // It names a pack at another address whether or not git asked for addresses.
    let (url, asked) = web_server(move |request| {
        let commit = "1".repeat(40);
        let (kind, lines) = if request.starts_with("GET ") {
            let lines = [
                "version 2\n",
                "ls-refs\n",
                "fetch\n",
                "object-format=sha1\n",
            ];
            ("advertisement", lines.map(line).concat())
        } else if request.contains("command=ls-refs") {
            ("result", line(format!("{commit} refs/heads/main\n")))
        } else {
            let empty = b"\x01PACK\0\0\0\x02\0\0\0\0\x02\x9d\x08\x82\x3b\xd8\xa8\xea\xb5\x10\xad\x6a\xc7\x5c\x82\x3c\xfd\x3e\xd3\x1e";
            let lines = [
                line("packfile-uris\n"),
                line(format!("{commit} {elsewhere}/large.pack\n")),
                b"0001".to_vec(),
                line("packfile\n"),
                line(empty),
            ];
            ("result", lines.concat())
        };
        let head = format!("200 OK\r\nContent-Type: application/x-git-upload-pack-{kind}");
        (head, [lines, b"0000".to_vec()].concat())
    });
    let shown = set_origin(&repo, &url);
    let input = json!({"remote": "origin", "url": shown});
    // A commit named by its id is asked for even when the server lists no branches.
    let commit = "1".repeat(40);
    let tracking = "refs/remotes/origin/x";
    for refspec in [
        commit.clone(),
        format!("{commit}:{tracking}"),
        format!("+{commit}:{tracking}"),
    ] {
        repo.git(&["config", "remote.origin.fetch", &refspec]);
        let refused = repo.refused("scm.fetch", input.clone());
        assert_eq!(refused, "git_refused", "{refspec}");
    }
    assert_eq!(asked.load(Ordering::SeqCst), 0);
    let refspec = "+refs/heads/*:refs/remotes/origin/*";
    repo.git(&["config", "remote.origin.fetch", refspec]);
    let _ = repo.call("scm.fetch", input);
    assert!(asked.load(Ordering::SeqCst) > 0);
    assert_eq!(reached.load(Ordering::SeqCst), 0);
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

#[test]
fn a_group_of_remotes_is_never_contacted_for_a_remote() {
    let Some(remote) = Remote::new() else { return };
    let repo = &remote.repo;
    // Two members with commits of their own, which their settings put on local branches.
    let members: Vec<(Repo, String)> = ["one", "two"]
        .into_iter()
        .map(|name| {
            let member = Repo::new(&[("a.txt", name)]).unwrap();
            repo.git(&["remote", "add", name, member.path().to_str().unwrap()]);
            let fetch = format!("remote.{name}.fetch");
            repo.git(&["config", &fetch, "+refs/heads/*:refs/heads/*"]);
            let commit = member.git(&["rev-parse", "HEAD"]).trim().to_owned();
            (member, commit)
        })
        .collect();
    remote.commit("mine");
    let push = as_previewed(&repo.ok("scm.push_preview", json!({})));
    let fetch = json!({"remote": "origin", "url": remote.url()});
    let sent = remote.at("main");
    repo.git(&["switch", "-q", "--detach"]);
    let before = repo.fingerprint();
    // Git ignores the case of the key.
    for key in ["remotes.origin", "Remotes.Origin"] {
        repo.git(&["config", key, "one two"]);
        assert_eq!(repo.refused("scm.fetch", fetch.clone()), "git_refused");
        assert_eq!(repo.refused("scm.push", push.clone()), "git_refused");
        assert_eq!(repo.fingerprint(), before);
        assert_eq!(remote.at("main"), sent);
        for (member, commit) in &members {
            assert!(!has_commit(repo, commit), "a member was contacted");
            assert_eq!(member.git(&["for-each-ref"]).lines().count(), 1);
        }
        repo.git(&["config", "--unset", key]);
    }
    // A group with another name is no reason to refuse.
    repo.git(&["config", "remotes.all", "origin one"]);
    repo.ok("scm.fetch", fetch);
    repo.ok("scm.push", push);
}

fn has_commit(repo: &Repo, oid: &str) -> bool {
    std::process::Command::new("git")
        .args(["cat-file", "-e", oid])
        .current_dir(repo.path())
        .output()
        .unwrap()
        .status
        .success()
}

#[test]
fn a_fetch_reports_branches_it_keeps_under_another_name() {
    let Some(remote) = Remote::new() else { return };
    let repo = &remote.repo;
    let theirs = remote.commit_elsewhere();
    let elsewhere = "+refs/heads/*:refs/remotes/upstream/*";
    repo.git(&["config", "remote.origin.fetch", elsewhere]);
    let done = repo.ok(
        "scm.fetch",
        json!({"remote": "origin", "url": remote.url()}),
    );
    assert_eq!(
        done["updated"],
        json!([{"name": "upstream/main", "before": null, "after": theirs}])
    );
}
