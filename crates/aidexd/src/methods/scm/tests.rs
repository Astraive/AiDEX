use std::{
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
};

use aidex_broker::{
    Origin, ToolInvocation,
    approvals::{ApprovalFilter, ApprovalStatus},
};
use aidex_native_sessions::digest;
use aidex_tools::ToolId;
use aidex_vault::{KdfParams, SecretString};

use super::*;
use crate::{errors::ErrorCode, lifecycle::ShutdownSignal, router::ClientInfo};

/// `git` on `root` with a fixed identity and no configuration of this machine.
fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(root)
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// A drive whose selected workspace is a repository with one commit.
struct Fixture {
    _drive: tempfile::TempDir,
    services: Arc<Services>,
    router: Router,
    ctx: CallContext,
    workspace: String,
    root: PathBuf,
}

impl Fixture {
    /// `None` on a machine without git.
    fn new() -> Option<Self> {
        Command::new("git").arg("--version").output().ok()?;
        let drive = crate::services::testing::temp_drive();
        let shutdown = ShutdownSignal::new();
        let services = Arc::new(Services::open(drive.path(), shutdown.clone()).unwrap());
        let workspace = services.workspaces().create_drive("project").unwrap();
        services.workspaces().select(&workspace.id).unwrap();
        let handle = services.workspaces().handle(&workspace.id).unwrap();
        let root = handle.root().display_root();
        git(&root, &["init", "-q"]);
        git(&root, &["config", "user.name", "Test"]);
        git(&root, &["config", "user.email", "test@example.com"]);
        fs::write(root.join("a.txt"), "one\n").unwrap();
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "first"]);
        let mut router = Router::new();
        crate::methods::register_all(&mut router, &services).unwrap();
        Some(Self {
            _drive: drive,
            services,
            router,
            ctx: CallContext::detached(ClientInfo::new("test", "1"), shutdown),
            workspace: workspace.id.to_string(),
            root,
        })
    }

    fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        self.router.call(&self.ctx, method, params)
    }

    fn ok(&self, method: &str, params: Value) -> Value {
        self.call(method, params.clone())
            .unwrap_or_else(|error| panic!("{method} {params}: {error:?}"))
    }

    /// The code and `data.reason` that `method` refuses `params` with.
    fn refused(&self, method: &str, params: Value) -> (ErrorCode, String) {
        match self.call(method, params.clone()) {
            Ok(value) => panic!("{method} {params} was not refused: {value}"),
            Err(error) => {
                let reason = error.data.as_ref().and_then(|data| data["reason"].as_str());
                (error.kind().unwrap(), reason.unwrap_or_default().to_owned())
            }
        }
    }

    fn write(&self, path: &str, content: &str) {
        fs::write(self.root.join(path), content).unwrap();
    }

    /// Put `document` in effect as the user's policy.
    fn policy(&self, document: &str) {
        let policies = self.services.paths().policies();
        let policies = self.services.paths().ensure_dir(&policies).unwrap();
        fs::write(policies.join("test.toml"), document).unwrap();
        self.ok("policy.reload", json!({}));
    }

    fn state(&self) -> Value {
        self.ok("scm.status", json!({}))["state"].clone()
    }

    fn offline(&self, offline: bool) {
        let status = self.ok("network.offline", json!({ "enabled": offline }));
        assert_eq!(status["offline"], offline);
    }

    /// A bare repository as the remote `origin`.
    fn remote(&self) -> tempfile::TempDir {
        let remote = tempfile::tempdir().unwrap();
        git(remote.path(), &["init", "-q", "--bare"]);
        let url = remote.path().to_str().unwrap();
        git(&self.root, &["remote", "add", "origin", url]);
        remote
    }

    fn waiting_approvals(&self) -> usize {
        let approvals = self
            .services
            .broker()
            .list_approvals(&ApprovalFilter::default());
        let approvals = approvals.unwrap();
        approvals
            .iter()
            .filter(|it| it.status() == ApprovalStatus::Pending)
            .count()
    }
}

#[test]
fn a_change_is_reviewed_staged_and_committed() {
    let Some(f) = Fixture::new() else { return };
    f.write("a.txt", "one\ntwo\n");
    let target = json!({"kind": "unstaged"});
    let list = f.ok(
        "scm.diff",
        json!({ "target": target, "workspace_id": f.workspace }),
    );
    assert_eq!(list["files"][0]["path"], "a.txt");
    let file = f.ok("scm.diff_file", json!({"target": target, "path": "a.txt"}));
    assert!(file["text"].as_str().unwrap().ends_with("+two\n"), "{file}");

    let staged = f.ok(
        "scm.stage",
        json!({
            "expected": f.state(),
            "hunks": {"path": "a.txt", "digest": file["digest"], "indices": [0]},
        }),
    );
    // Each change answers with the state the next one takes.
    let commit = json!({"expected": staged["state"], "message": "second"});
    let done = f.ok("scm.commit", commit.clone());
    assert_eq!(git(&f.root, &["rev-parse", "HEAD"]), done["oid"]);
    assert_eq!(git(&f.root, &["show", "HEAD:a.txt"]), "one\ntwo");
    assert_eq!(done["state"], f.state());

    let head = git(&f.root, &["rev-parse", "HEAD"]);
    let stale = (ErrorCode::Conflict, "stale".to_owned());
    assert_eq!(f.refused("scm.commit", commit), stale);
    assert_eq!(git(&f.root, &["rev-parse", "HEAD"]), head);
}

#[test]
fn a_change_can_be_named_in_any_script() {
    let Some(f) = Fixture::new() else { return };
    let new = json!({"expected": f.state(), "name": "menü"});
    f.ok("scm.create_branch", new);
    f.write("メモ", "語\n");
    let shown = json!({"target": {"kind": "unstaged"}, "path": "メモ"});
    assert_eq!(f.ok("scm.diff_file", shown)["additions"], 1);
    f.ok("scm.stage", json!({"expected": f.state(), "all": true}));
    let commit = json!({"expected": f.state(), "message": "修复登录问题 🎉"});
    f.ok("scm.commit", commit);
    assert_eq!(
        git(&f.root, &["log", "-1", "--format=%s", "menü"]),
        "修复登录问题 🎉"
    );
    let back = json!({"expected": f.state(), "branch": "main"});
    assert_eq!(f.ok("scm.switch", back)["previous"], "menü");
}

#[test]
fn branches_are_created_and_switched() {
    let Some(f) = Fixture::new() else { return };
    let created = f.ok(
        "scm.create_branch",
        json!({"expected": f.state(), "name": "topic"}),
    );
    assert_eq!(created["state"]["branch"], "topic");
    f.write("a.txt", "two\n");
    let switch = json!({"expected": created["state"], "branch": "main"});
    let dirty = (ErrorCode::Conflict, "uncommitted_changes".to_owned());
    assert_eq!(f.refused("scm.switch", switch.clone()), dirty);
    f.write("a.txt", "one\n");
    assert_eq!(f.ok("scm.switch", switch)["previous"], "topic");
    let branches = f.ok("scm.branches", Value::Null);
    assert_eq!(branches["current"], "main");
    assert_eq!(branches["total"], 2);
}

/// The strictest profile asks about every change. The user has already decided, so
/// nothing is left waiting, and the audit log holds the call.
#[test]
fn the_call_of_the_user_is_the_approval() {
    let Some(f) = Fixture::new() else { return };
    f.policy(
        "schema_version = 1\nscope = \"global\"\n[[rules]]\nid = \"ask\"\n\
         action = \"git.commit\"\nverdict = \"require_approval\"\n",
    );
    f.write("a.txt", "two\n");
    let staged = f.ok("scm.stage", json!({"expected": f.state(), "all": true}));
    let done = f.ok(
        "scm.commit",
        json!({"expected": staged["state"], "message": "second"}),
    );
    assert_eq!(f.waiting_approvals(), 0);
    let events = f
        .ok("events.replay", json!({"after": 0, "limit": 256}))
        .to_string();
    assert!(
        events.contains("scm.commit")
            && events.contains("approval.")
            && events.contains("tool.completed"),
        "{events}"
    );

    // The strictest profile also wants a sandbox, and refuses where there is none.
    f.ok("policy.profile.set", json!({"profile": "safe"}));
    f.write("a.txt", "three\n");
    let stage = json!({"expected": done["state"], "all": true});
    if aidex_tools::sandbox_can_contain(f.services.broker().sandbox()) {
        f.ok("scm.stage", stage);
        assert_eq!(f.waiting_approvals(), 0);
    } else {
        let denied = (ErrorCode::PolicyDenied, "policy_denied".to_owned());
        assert_eq!(f.refused("scm.stage", stage), denied);
        assert_eq!(f.state(), done["state"]);
    }
}

#[test]
fn a_submodule_the_repository_ignores_is_shown_where_it_is_committed() {
    let (Some(library), Some(f)) = (Fixture::new(), Fixture::new()) else {
        return;
    };
    let url = library.root.to_str().unwrap();
    let add = ["-c", "protocol.file.allow=always", "submodule", "add", "-q"];
    git(&f.root, &[&add[..], &[url, "lib"]].concat());
    git(&f.root, &["commit", "-qm", "add lib"]);
    let paths = |target: Value| {
        let files = f.ok("scm.diff", json!({ "target": target }))["files"].clone();
        let files = files.as_array().unwrap().iter();
        files.map(|file| file["path"].clone()).collect::<Vec<_>>()
    };
    let staged = json!({"kind": "staged"});
    for settings in [".gitmodules", ".git/config"] {
        git(
            &f.root,
            &["config", "-f", settings, "submodule.lib.ignore", "all"],
        );
        git(&f.root, &["commit", "-qam", "settings", "--allow-empty"]);
        git(
            &f.root.join("lib"),
            &["commit", "-q", "--allow-empty", "-m", "moved"],
        );
        git(&f.root, &["add", "--force", "lib"]);
        assert_eq!(paths(staged.clone()), ["lib"], "{settings}");
        let patch = f.ok("scm.diff_file", json!({"target": staged, "path": "lib"}));
        assert!(patch["text"].as_str().unwrap().contains("+Subproject"));
        let commit = json!({"expected": f.state(), "message": "moved"});
        f.ok("scm.commit", commit);
        let commit = json!({"kind": "commit", "rev": "HEAD"});
        assert_eq!(paths(commit), ["lib"], "{settings}");
    }
}

#[test]
fn what_policy_denies_stays_denied() {
    let Some(f) = Fixture::new() else { return };
    f.policy(
        "schema_version = 1\nscope = \"global\"\n[[rules]]\nid = \"no-commits\"\n\
         action = \"git.commit\"\nverdict = \"deny\"\n",
    );
    f.write("a.txt", "two\n");
    let before = f.state();
    let stage = json!({"expected": before, "all": true});
    let denied = (ErrorCode::PolicyDenied, "policy_denied".to_owned());
    assert_eq!(f.refused("scm.stage", stage), denied);
    assert_eq!(f.state(), before);

    f.ok("emergency.stop", json!({}));
    let create = json!({"expected": before, "name": "topic"});
    let stopped = (ErrorCode::PolicyDenied, "emergency_stop".to_owned());
    assert_eq!(f.refused("scm.create_branch", create), stopped);
    assert_eq!(f.state(), before);
}

/// Policy judges a fetch and a push by the address they go to.
#[test]
fn policy_sees_where_a_transfer_goes() {
    let Some(f) = Fixture::new() else { return };
    f.policy(
        "schema_version = 1\nscope = \"global\"\n[network]\nlocal_network = \"deny\"\n\
         allow_domains = [\"git.example.com\"]\n",
    );
    let local = "http://10.255.255.1/x.git";
    git(&f.root, &["remote", "add", "origin", local]);
    let preview = f.ok("scm.push_preview", json!({}));
    let push = json!({
        "branch": "main",
        "remote": "origin",
        "remote_branch": "main",
        "digest": preview["digest"],
    });
    let fetch = |url: &str| json!({"remote": "origin", "url": url});
    let denied = (ErrorCode::PolicyDenied, "policy_denied".to_owned());
    assert_eq!(f.refused("scm.fetch", fetch(local)), denied);
    assert_eq!(f.refused("scm.push", push.clone()), denied);

    // The strictest profile lets only listed addresses through.
    f.ok("policy.profile.set", json!({"profile": "safe"}));
    let is_denied = |tool: &str, input: Value| {
        let call = ToolInvocation::new(
            EntityId::new("ses_test").unwrap(),
            EntityId::new(f.workspace.as_str()).unwrap(),
            ToolId::new(tool).unwrap(),
            input,
            Origin::User,
        );
        let explained = f.services.broker().explain(&call).unwrap();
        explained.decision.verdict.is_deny()
    };
    for (url, expected) in [
        ("https://git.example.com/x.git", false),
        ("https://git.example.org/x.git", true),
    ] {
        git(&f.root, &["remote", "set-url", "origin", url]);
        assert_eq!(is_denied("scm.fetch", fetch(url)), expected, "{url}");
        assert_eq!(is_denied("scm.push", push.clone()), expected, "{url}");
    }
}

#[test]
fn a_push_goes_where_the_preview_said_and_never_while_offline() {
    let Some(f) = Fixture::new() else { return };
    let remote = f.remote();
    let preview = f.ok("scm.push_preview", json!({}));
    assert_eq!(preview["url"], remote.path().to_str().unwrap());
    let push = json!({
        "branch": preview["branch"],
        "remote": preview["remote"],
        "remote_branch": preview["remote_branch"],
        "digest": preview["digest"],
    });
    let fetch = json!({"remote": "origin", "url": preview["url"]});
    f.offline(true);
    let offline = (ErrorCode::Unavailable, "offline".to_owned());
    assert_eq!(f.refused("scm.push", push.clone()), offline);
    assert_eq!(f.refused("scm.fetch", fetch.clone()), offline);
    assert_eq!(git(remote.path(), &["for-each-ref"]), "");
    f.offline(false);
    let pushed = f.ok("scm.push", push);
    assert_eq!(pushed["upstream_set"], true);
    assert_eq!(git(remote.path(), &["rev-parse", "main"]), pushed["oid"]);
    assert_eq!(f.ok("scm.fetch", fetch)["total"], 0);
}

#[test]
fn going_offline_ends_a_running_fetch() {
    let Some(f) = Fixture::new() else { return };
    // A server that takes the connection and never answers.
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/x.git", server.local_addr().unwrap());
    git(&f.root, &["remote", "add", "origin", &url]);
    std::thread::scope(|scope| {
        let fetch = scope.spawn(|| f.refused("scm.fetch", json!({"remote": "origin", "url": url})));
        // Fails instead of waiting forever when the fetch ends without connecting.
        server.set_nonblocking(true).unwrap();
        let connection = loop {
            match server.accept() {
                Ok((connection, _)) => break connection,
                Err(_) => assert!(!fetch.is_finished(), "{:?}", fetch.join()),
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        f.offline(true);
        let offline = (ErrorCode::Unavailable, "offline".to_owned());
        assert_eq!(fetch.join().unwrap(), offline);
        drop(connection);
    });
}

/// Offline mode can be turned on at any moment between the look at the switch and the
/// start of git, while the call is planned, judged, approved, and recorded.
#[test]
fn a_fetch_that_has_not_started_yet_never_does_once_offline() {
    let Some(f) = Fixture::new() else { return };
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let url = format!("http://{}/x.git", server.local_addr().unwrap());
    git(&f.root, &["remote", "add", "origin", &url]);
    let workspace = EntityId::new(f.workspace.as_str()).unwrap();
    let transfer = scm::Transfer::start(&f.services).unwrap();
    f.offline(true);
    let input = json!({"remote": "origin", "url": url});
    let error = transfer
        .run(&f.services, workspace, "scm.fetch", input)
        .unwrap_err();
    assert_eq!(error.kind(), Some(ErrorCode::Unavailable));
    assert_eq!(error.data.unwrap()["reason"], "offline");
    assert!(server.accept().is_err(), "the server was contacted");
    assert!(scm::Transfer::start(&f.services).is_err());
    f.offline(false);
    assert!(scm::Transfer::start(&f.services).is_ok());
}

#[test]
fn only_the_methods_run_the_tools_behind_them() {
    let Some(f) = Fixture::new() else { return };
    let listed = f.ok("tool.list", Value::Null);
    let listed = listed["tools"].as_array().unwrap();
    assert!(listed.iter().any(|tool| tool["id"] == "git.push"));
    let own = |tool: &&Value| tool["id"].as_str().unwrap().starts_with("scm.");
    assert_eq!(listed.iter().find(own), None);
    let session = f.ok(
        "session.create",
        json!({"workspace_id": f.workspace, "agent_id": "aidex", "title": "x"}),
    );
    let input = json!({"expected": f.state(), "all": true});
    let invoke = json!({"session": session["id"], "tool": "scm.stage", "input": input});
    assert_eq!(f.refused("tool.invoke", invoke).0, ErrorCode::InvalidParams);
}

#[test]
fn a_call_names_a_workspace_that_exists_and_is_a_repository() {
    let Some(f) = Fixture::new() else { return };
    assert_eq!(
        f.refused("scm.status", json!([])).0,
        ErrorCode::InvalidParams
    );
    let odd = json!({"workspace_id": 5});
    assert_eq!(f.refused("scm.status", odd).0, ErrorCode::InvalidParams);
    let unknown = json!({"workspace_id": "ws_unknown"});
    assert_eq!(f.refused("scm.status", unknown).0, ErrorCode::NotFound);
    let (code, reason) = f.refused("scm.status", json!({"extra": true}));
    assert_eq!(
        (code, reason.as_str()),
        (ErrorCode::InvalidArgument, "invalid_input")
    );
    let plain = f.services.workspaces().create_drive("plain").unwrap();
    let plain = json!({"workspace_id": plain.id});
    let (_, reason) = f.refused("scm.status", plain);
    assert_eq!(reason, "not_a_repository");
}

/// A conversation of the workspace with two turns. The first writes `a.txt` twice and
/// creates `new.txt`; the second, which a subtask of it carries out, edits `a.txt`.
fn conversation(f: &Fixture) -> String {
    let vault = f.services.vault();
    vault.set_kdf_params(KdfParams::new(8, 1, 1).unwrap());
    let passphrase = SecretString::from("fixture-passphrase".to_owned());
    vault.init(&passphrase, false).unwrap();
    let store = f.services.native().store();
    let config = json!({"provider_id": "p", "model_id": "m", "workspace_id": f.workspace});
    let session = store
        .create(serde_json::from_value(config).unwrap())
        .unwrap()
        .id;
    let run = |id: &str, parent: Option<&str>| {
        json!({
            "id": id, "session_id": session, "parent_run_id": parent, "status": "completed",
            "steps": 1, "error": null, "created_at": 1, "updated_at": 1,
        })
    };
    let edit = |run: &str, path: &str, before: Option<&str>, after: &str| {
        json!({
            "id": format!("{run}-{path}-{after}"), "run_id": run, "path": path,
            "before": before, "after_digest": digest(after.as_bytes()),
        })
    };
    let runs = [
        run("one", None),
        run("two", None),
        run("two_sub", Some("two")),
    ];
    let checkpoints = [
        edit("one", "a.txt", Some("one\n"), "x\n"),
        edit("one", "a.txt", Some("x\n"), "one\ntwo\n"),
        edit("one", "new.txt", None, "new\n"),
        edit("two_sub", "a.txt", Some("one\ntwo\n"), "one\n2\n"),
    ];
    store
        .update(&session, |detail| {
            for run in &runs {
                detail
                    .runs
                    .push(serde_json::from_value(run.clone()).unwrap());
            }
            for checkpoint in &checkpoints {
                let checkpoint = serde_json::from_value(checkpoint.clone()).unwrap();
                detail.checkpoints.push(checkpoint);
            }
            Ok(())
        })
        .unwrap();
    f.write("a.txt", "one\n2\n");
    f.write("new.txt", "new\n");
    session
}

#[test]
fn a_turn_shows_what_it_changed_and_nothing_later() {
    let Some(f) = Fixture::new() else { return };
    let session = conversation(&f);
    let turn = |run: &str| json!({"kind": "turn", "session_id": session, "run_id": run});
    let list = f.ok("scm.diff", json!({"target": turn("one")}));
    let shown: Vec<_> = list["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| {
            (
                file["path"].clone(),
                file["kind"].clone(),
                file["additions"].clone(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (json!("a.txt"), json!("modified"), json!(1)),
            (json!("new.txt"), json!("added"), json!(1)),
        ]
    );
    let patch =
        |run: &str, path: &str| f.ok("scm.diff_file", json!({"target": turn(run), "path": path}));
    let first = patch("one", "a.txt");
    assert!(
        first["text"]
            .as_str()
            .unwrap()
            .ends_with("@@ -1,1 +1,2 @@\n one\n+two\n")
    );
    // Checkpoints are not the index, so nothing here can be staged.
    assert_eq!(first["hunks"], json!([]));
    let second = patch("two", "a.txt");
    assert!(
        second["text"].as_str().unwrap().ends_with("-two\n+2\n"),
        "{second}"
    );
    assert_eq!(second["edited_later"], false);

    // The user goes on where the second turn stopped.
    f.write("a.txt", "one\n2\nmine\n");
    assert_eq!(patch("one", "a.txt"), first);
    let edited = patch("two", "a.txt");
    assert_eq!(edited["edited_later"], true);
    assert!(edited["text"].as_str().unwrap().ends_with("+mine\n"));
    let old = json!({"target": turn("two"), "path": "a.txt", "digest": second["digest"]});
    let stale = (ErrorCode::Conflict, "stale".to_owned());
    assert_eq!(f.refused("scm.diff_file", old), stale);
}

#[test]
fn a_turn_is_looked_up_in_its_own_workspace() {
    let Some(f) = Fixture::new() else { return };
    let session = conversation(&f);
    let missing = (ErrorCode::NotFound, "turn_not_found".to_owned());
    let ask = |session: &str, run: &str| json!({"target": {"kind": "turn", "session_id": session, "run_id": run}});
    assert_eq!(f.refused("scm.diff", ask(&session, "three")), missing);
    assert_eq!(f.refused("scm.diff", ask("nses_unknown", "one")), missing);
    let other = f.services.workspaces().create_drive("other").unwrap();
    let mut elsewhere = ask(&session, "one");
    elsewhere["workspace_id"] = json!(other.id);
    assert_eq!(f.refused("scm.diff", elsewhere), missing);
    let mut file = ask(&session, "one");
    file["path"] = json!("b.txt");
    assert_eq!(f.refused("scm.diff_file", file), missing);

    f.ok("vault.lock", Value::Null);
    let (code, _) = f.refused("scm.diff", ask(&session, "one"));
    assert_eq!(code, ErrorCode::VaultLocked);
}
