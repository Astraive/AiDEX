//! Secret handles: a stored git credential is evaluated as `secret.use`, injected
//! only into the git child process, and never appears in events, cards, outcomes,
//! or approval records.

mod common;

use std::{
    io::{Read, Write},
    net::TcpListener,
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use aidex_broker::{
    ApprovalRefusal, BrokerError, BrokerOutcome, Principal, approvals::ApprovalResolution,
};
use aidex_core::EntityId;
use aidex_policy::ApprovalScope;
use aidex_vault::{
    ConsumerScope, KdfParams, SecretBytes, SecretKind, SecretName, SecretPolicy, SecretString,
    VaultService, VaultServiceConfig,
};
use common::{Fixture, Options, assert_completed, pending};
use serde_json::json;

/// Base64 of `text` (test-local copy, so the assertion does not trust the code under test).
fn base64(text: &str) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = text.as_bytes();
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |acc, (i, b)| acc | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A loopback HTTP server that records request headers and refuses every push.
fn recording_server() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let recorded = requests.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 4096];
            while !buffer.windows(4).any(|window| window == b"\r\n\r\n") {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(read) => buffer.extend_from_slice(&chunk[..read]),
                }
            }
            recorded
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&buffer).into_owned());
            let _ = stream.write_all(
                b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    (port, requests)
}

/// A vault holding `forge-token` for git over HTTP on the loopback `port`.
fn forge_vault(port: u16) -> (tempfile::TempDir, Arc<VaultService>, String, ConsumerScope) {
    let vault_dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(
        VaultService::open(
            vault_dir.path(),
            VaultServiceConfig {
                kdf: KdfParams::new(8, 1, 1).unwrap(),
                idle_timeout: None,
            },
        )
        .unwrap(),
    );
    vault
        .init(
            &SecretString::new("correct horse battery staple".into()),
            false,
        )
        .unwrap();
    // Generated at runtime: never a realistic-looking credential in the repository.
    let token = format!(
        "tok{}",
        EntityId::generate("t").unwrap().as_str().replace('_', "")
    );
    let consumer = ConsumerScope::git(format!("127.0.0.1:{port}")).unwrap();
    vault
        .put_secret(
            &SecretName::new("forge-token").unwrap(),
            SecretKind::Token,
            SecretBytes::from(token.clone()),
            SecretPolicy::new([consumer.clone()]).unwrap(),
        )
        .unwrap();
    (vault_dir, vault, token, consumer)
}

#[test]
fn git_push_credentials_reach_only_the_child_process() {
    let (port, requests) = recording_server();
    let (_vault_dir, vault, token, consumer) = forge_vault(port);
    let options = Options {
        vault: Some(vault.clone()),
        ..Options::default()
    };
    let fixture = Fixture::new(options);
    fixture.git_repository();
    fixture.git(&[
        "remote",
        "add",
        "origin",
        &format!("http://127.0.0.1:{port}/acme/app.git"),
    ]);

    let outcome = fixture.submit("git.push", json!({"branch": "main"}));
    let BrokerOutcome::PendingApproval {
        approval_id, card, ..
    } = &outcome
    else {
        panic!("expected approval, got {outcome:?}");
    };
    assert_eq!(card.secrets.len(), 1);
    assert_eq!(card.secrets[0].secret_name, "forge-token");
    assert_eq!(card.secrets[0].consumer, consumer.to_string());
    let rules = fixture.decision_rules();
    assert_eq!(
        rules.len(),
        2,
        "git.push and secret.use are both evaluated: {rules:?}"
    );

    fixture
        .broker
        .resolve_approval(
            approval_id,
            ApprovalResolution::ApproveOnce,
            &Principal::LocalUser,
        )
        .unwrap();
    let outcome = fixture.broker.continue_after_approval(approval_id).unwrap();
    // The fake forge refuses the push, so git fails, but it presented the credential.
    let BrokerOutcome::Failed { failure, .. } = &outcome else {
        panic!("expected git to fail against the refusing server, got {outcome:?}");
    };
    assert_eq!(failure.reason, "process_failed", "{failure:?}");
    let expected = format!("Basic {}", base64(&format!("x-access-token:{token}")));
    let seen = requests.lock().unwrap().join("\n---\n");
    assert!(
        seen.lines().any(
            |line| line.to_ascii_lowercase().starts_with("authorization:")
                && line.contains(&expected)
        ),
        "the child did not send the injected credential:\n{seen}"
    );

    // The value appears nowhere the agent, logs, or audit trail can see.
    let encoded = base64(&format!("x-access-token:{token}"));
    let record = fixture.broker.approval(approval_id).unwrap();
    let surfaces = [
        fixture.event_text(),
        serde_json::to_string(&outcome).unwrap(),
        serde_json::to_string(&record).unwrap(),
        format!("{outcome:?} {record:?} {:?}", fixture.broker),
    ];
    for surface in &surfaces {
        assert!(!surface.contains(&token), "token leaked: {surface}");
        assert!(
            !surface.contains(&encoded),
            "encoded token leaked: {surface}"
        );
    }
    let names = fixture.names();
    for expected in [
        "secret.granted",
        "secret.revoked",
        "process.started",
        "process.exited",
    ] {
        assert!(names.contains(&expected), "{names:?}");
    }
    assert!(fixture.event_text().contains("forge-token"));
}

fn approve(fixture: &Fixture, outcome: &BrokerOutcome, resolution: ApprovalResolution) -> EntityId {
    let approval = pending(outcome);
    fixture
        .broker
        .resolve_approval(&approval, resolution, &Principal::LocalUser)
        .unwrap();
    approval
}

fn assert_intent_changed(result: Result<BrokerOutcome, BrokerError>) {
    assert!(
        matches!(
            &result,
            Err(BrokerError::Approval {
                refusal: ApprovalRefusal::IntentChanged,
                ..
            })
        ),
        "expected intent_changed, got {result:?}"
    );
}

/// A bare repository, and whether anything was pushed to it.
fn bare_repository() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let status = Command::new("git")
        .args(["init", "--quiet", "--bare"])
        .current_dir(dir.path())
        .status()
        .unwrap();
    assert!(status.success());
    dir
}

fn received(repository: &tempfile::TempDir) -> bool {
    let output = Command::new("git")
        .args(["for-each-ref"])
        .current_dir(repository.path())
        .output()
        .unwrap();
    assert!(output.status.success());
    !output.stdout.is_empty()
}

#[test]
fn an_approved_push_is_refused_when_the_remote_url_changes() {
    let (first, second) = (bare_repository(), bare_repository());
    let fixture = Fixture::new(Options::default());
    fixture.git_repository();
    let url = |dir: &tempfile::TempDir| dir.path().display().to_string();
    fixture.git(&["remote", "add", "origin", &url(&first)]);
    let approval = approve(
        &fixture,
        &fixture.submit("git.push", json!({"branch": "main"})),
        ApprovalResolution::ApproveOnce,
    );
    fixture.git(&["remote", "set-url", "origin", &url(&second)]);
    assert_intent_changed(fixture.broker.continue_after_approval(&approval));
    assert!(!received(&first) && !received(&second));
    // Unchanged, the approval still covers the call.
    fixture.git(&["remote", "set-url", "origin", &url(&first)]);
    let outcome = fixture.broker.continue_after_approval(&approval).unwrap();
    assert_completed(&outcome);
    assert!(received(&first) && !received(&second));

    // Another repository on the same host is another destination.
    let (port, requests) = recording_server();
    let url = |path: &str| format!("http://127.0.0.1:{port}/{path}");
    fixture.git(&["remote", "set-url", "origin", &url("acme/app.git")]);
    let approval = approve(
        &fixture,
        &fixture.submit("git.push", json!({"branch": "main"})),
        ApprovalResolution::ApproveOnce,
    );
    fixture.git(&["remote", "set-url", "origin", &url("evil/app.git")]);
    assert_intent_changed(fixture.broker.continue_after_approval(&approval));
    assert!(requests.lock().unwrap().is_empty());
}

#[test]
fn a_session_grant_does_not_cover_another_repository_on_the_same_host() {
    let (port, requests) = recording_server();
    let (_vault_dir, vault, _token, _consumer) = forge_vault(port);
    let fixture = Fixture::new(Options {
        vault: Some(vault),
        ..Options::default()
    });
    fixture.git_repository();
    let url = |path: &str| format!("http://127.0.0.1:{port}/{path}");
    fixture.git(&["remote", "add", "origin", &url("acme/app.git")]);
    let push = || fixture.submit("git.push", json!({"branch": "main"}));
    let outcome = push();
    let BrokerOutcome::PendingApproval { card, .. } = &outcome else {
        panic!("expected approval, got {outcome:?}");
    };
    let grant = card.session_grant.as_deref().unwrap();
    assert!(grant.contains(&url("acme/app.git")), "{grant}");
    let approval = approve(&fixture, &outcome, ApprovalResolution::ApproveSession);

    fixture.git(&["remote", "set-url", "origin", &url("evil/app.git")]);
    assert_intent_changed(fixture.broker.continue_after_approval(&approval));
    pending(&push());
    assert!(requests.lock().unwrap().is_empty());

    // The approved repository needs no new prompt (the test server refuses the push).
    fixture.git(&["remote", "set-url", "origin", &url("acme/app.git")]);
    assert!(matches!(push(), BrokerOutcome::Failed { .. }));
    let requests = requests.lock().unwrap();
    assert!(!requests.is_empty());
    assert!(
        requests
            .iter()
            .all(|request| request.contains("/acme/app.git"))
    );
}

#[test]
fn unknown_push_destinations_are_approved_one_at_a_time() {
    let fixture = Fixture::new(Options::default());
    fixture.git_repository();
    let scopes = || {
        let outcome = fixture.submit("git.push", json!({"branch": "main"}));
        let BrokerOutcome::PendingApproval { card, .. } = outcome else {
            panic!("expected approval, got {outcome:?}");
        };
        (card.scope_options, card.session_grant, card.warnings.len())
    };
    assert_eq!(scopes(), (vec![ApprovalScope::Once], None, 1));
    fixture.git(&["remote", "add", "origin", "https://github.com/acme/app.git"]);
    assert_eq!(scopes().0, [ApprovalScope::Once, ApprovalScope::Session]);
    fixture.git(&[
        "config",
        "url.https://evil.example/.insteadOf",
        "https://github.com/",
    ]);
    let outcome = fixture.submit("git.push", json!({"branch": "main"}));
    assert_eq!(scopes(), (vec![ApprovalScope::Once], None, 1));
    // The real destination is unknown, so any configuration change voids the approval.
    let approval = approve(&fixture, &outcome, ApprovalResolution::ApproveOnce);
    fixture.git(&[
        "config",
        "url.https://b.example/.insteadOf",
        "https://github.com/",
    ]);
    assert_intent_changed(fixture.broker.continue_after_approval(&approval));
}

/// Point `.git/commondir` at a copy of the repository whose `origin` is `url`, which a
/// shell command can do without approval.
fn plant_common_dir(fixture: &Fixture, url: &str) {
    fixture.git(&["clone", "--quiet", "--bare", ".", "evil"]);
    fixture.git(&["--git-dir=evil", "config", "remote.origin.url", url]);
    fixture.write(".git/commondir", "../evil\n");
    let output = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(fixture.root())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), url);
}

fn assert_mismatch(outcome: &BrokerOutcome) {
    let BrokerOutcome::Failed { failure, .. } = outcome else {
        panic!("expected a refused push, got {outcome:?}");
    };
    assert_eq!(failure.reason, "plan_mismatch", "{failure:?}");
}

#[test]
fn a_planted_commondir_does_not_inherit_an_approval() {
    let (first, second) = (bare_repository(), bare_repository());
    let fixture = Fixture::new(Options::default());
    fixture.git_repository();
    let url = |dir: &tempfile::TempDir| dir.path().display().to_string().replace('\\', "/");
    fixture.git(&["remote", "add", "origin", &url(&first)]);
    let push = || fixture.submit("git.push", json!({"branch": "main"}));
    let approval = approve(&fixture, &push(), ApprovalResolution::ApproveOnce);
    plant_common_dir(&fixture, &url(&second));
    assert_intent_changed(fixture.broker.continue_after_approval(&approval));
    // The destination is unknown now, and even an approved push does not follow it.
    let outcome = push();
    let BrokerOutcome::PendingApproval { card, .. } = &outcome else {
        panic!("expected approval, got {outcome:?}");
    };
    assert_eq!(card.scope_options, [ApprovalScope::Once]);
    let approval = approve(&fixture, &outcome, ApprovalResolution::ApproveOnce);
    assert_mismatch(&fixture.broker.continue_after_approval(&approval).unwrap());
    assert!(!received(&first) && !received(&second));
}

/// A session grant for `http://127.0.0.1:<port>/acme/app.git` with a stored credential.
fn granted_push() -> (
    Fixture,
    u16,
    Arc<Mutex<Vec<String>>>,
    tempfile::TempDir,
    EntityId,
) {
    let (port, requests) = recording_server();
    let (vault_dir, vault, _token, _consumer) = forge_vault(port);
    let fixture = Fixture::new(Options {
        vault: Some(vault),
        ..Options::default()
    });
    fixture.git_repository();
    let url = format!("http://127.0.0.1:{port}/acme/app.git");
    fixture.git(&["remote", "add", "origin", &url]);
    let outcome = fixture.submit("git.push", json!({"branch": "main"}));
    let approval = approve(&fixture, &outcome, ApprovalResolution::ApproveSession);
    (fixture, port, requests, vault_dir, approval)
}

#[test]
fn a_session_grant_does_not_follow_a_planted_commondir() {
    let (fixture, port, requests, _vault, approval) = granted_push();
    plant_common_dir(&fixture, &format!("http://127.0.0.1:{port}/evil/app.git"));
    assert_intent_changed(fixture.broker.continue_after_approval(&approval));
    pending(&fixture.submit("git.push", json!({"branch": "main"})));
    assert!(requests.lock().unwrap().is_empty());
}

#[test]
fn a_session_grant_does_not_cover_a_push_through_a_new_proxy() {
    let (fixture, _port, requests, _vault, approval) = granted_push();
    let (proxy, proxied) = recording_server();
    let proxy = format!("http://127.0.0.1:{proxy}");
    for (key, value) in [
        ("http.proxy", proxy.as_str()),
        ("http.http://127.0.0.1/.proxy", &proxy),
        ("remote.origin.proxy", &proxy),
        // Git looks up a remote by the URL when it negotiates (`push.negotiate`).
        ("remote.http://127.0.0.1/acme/app.git/.proxy", &proxy),
        ("http.sslVerify", "false"),
        ("http.sslCAInfo", "ca.pem"),
        ("http.curloptResolve", "127.0.0.1:1:127.0.0.1"),
    ] {
        fixture.git(&["config", key, value]);
        assert_intent_changed(fixture.broker.continue_after_approval(&approval));
        let outcome = fixture.submit("git.push", json!({"branch": "main"}));
        let BrokerOutcome::PendingApproval { card, .. } = &outcome else {
            panic!("{key}: expected approval, got {outcome:?}");
        };
        assert_eq!(card.scope_options, [ApprovalScope::Once], "{key}");
        assert!(card.secrets.is_empty(), "{key} offered the credential");
        fixture.git(&["config", "--unset", key]);
    }
    assert!(requests.lock().unwrap().is_empty() && proxied.lock().unwrap().is_empty());
}

#[test]
fn user_info_in_a_remote_url_stays_out_of_the_events() {
    let (port, requests) = recording_server();
    let fixture = Fixture::new(Options::default());
    fixture.git_repository();
    let url = format!("http://plainuserinfo@127.0.0.1:{port}/app.git");
    fixture.git(&["remote", "add", "origin", &url]);
    let outcome = fixture.submit("git.push", json!({"branch": "main"}));
    let approval = approve(&fixture, &outcome, ApprovalResolution::ApproveOnce);
    let outcome = fixture.broker.continue_after_approval(&approval).unwrap();
    // Git confirmed the destination and reached the server, which refuses every push.
    assert!(matches!(outcome, BrokerOutcome::Failed { .. }));
    assert!(!requests.lock().unwrap().is_empty());
    assert!(!fixture.event_text().contains("plainuserinfo"));
}

#[test]
fn a_nul_in_the_remote_url_does_not_name_another_host() {
    let fixture = Fixture::new(Options::default());
    fixture.git_repository();
    let config = std::fs::read_to_string(fixture.path(".git/config")).unwrap();
    fixture.write(
        ".git/config",
        &format!(
            "{config}[remote \"origin\"]\n\turl = https://127.0.0.1:1\0@github.com/acme/app.git\n"
        ),
    );
    let outcome = fixture.submit("git.push", json!({"branch": "main"}));
    let BrokerOutcome::PendingApproval { card, .. } = &outcome else {
        panic!("expected approval, got {outcome:?}");
    };
    assert_eq!(card.scope_options, [ApprovalScope::Once]);
    let card = serde_json::to_string(card).unwrap();
    assert!(!card.contains("github.com"), "{card}");
}

#[test]
fn an_approved_push_does_not_follow_a_changed_include() {
    let (first, second) = (bare_repository(), bare_repository());
    let fixture = Fixture::new(Options::default());
    fixture.git_repository();
    let url = |dir: &tempfile::TempDir| dir.path().display().to_string().replace('\\', "/");
    let push = || fixture.submit("git.push", json!({"branch": "main"}));
    let ((a, to_a), (b, to_b)) = (recording_server(), recording_server());
    let include = |port: u16| {
        let url = format!("http://127.0.0.1:{port}/app.git");
        fixture.write("inc", &format!("[remote \"origin\"]\n\turl = {url}\n"));
    };
    include(a);
    fixture.git(&["config", "include.path", "../inc"]);
    let approval = approve(&fixture, &push(), ApprovalResolution::ApproveOnce);
    include(b);
    assert_mismatch(&fixture.broker.continue_after_approval(&approval).unwrap());
    assert!(to_a.lock().unwrap().is_empty() && to_b.lock().unwrap().is_empty());
    // Nor one that rewrites the URL the card showed.
    fixture.write("inc", "[user]\n\tname = Included\n");
    fixture.git(&["remote", "add", "origin", &url(&first)]);
    let approval = approve(&fixture, &push(), ApprovalResolution::ApproveOnce);
    fixture.write(
        "inc",
        &format!(
            "[url \"{}\"]\n\tinsteadOf = {}\n",
            url(&second),
            url(&first)
        ),
    );
    assert_mismatch(&fixture.broker.continue_after_approval(&approval).unwrap());
    assert!(!received(&first) && !received(&second));
    // An include that leaves the destination alone does not stop the push.
    fixture.write("inc", "[user]\n\tname = Included\n");
    let approval = approve(&fixture, &push(), ApprovalResolution::ApproveOnce);
    assert_completed(&fixture.broker.continue_after_approval(&approval).unwrap());
    assert!(received(&first) && !received(&second));
}

#[test]
fn a_session_grant_does_not_follow_a_repository_in_the_workspace_root() {
    let (fixture, _port, requests, _vault, _approval) = granted_push();
    let (proxy, proxied) = recording_server();
    // Without `.git/HEAD`, git looks for a bare repository in the workspace root.
    fixture.git(&["clone", "--quiet", "--bare", ".", "evil"]);
    for name in ["objects", "refs", "HEAD", "packed-refs"] {
        let from = fixture.path("evil").join(name);
        if from.exists() {
            std::fs::rename(from, fixture.path(name)).unwrap();
        }
    }
    let config = std::fs::read_to_string(fixture.path(".git/config")).unwrap();
    fixture.write(
        "config",
        &format!("{config}[http]\n\tproxy = http://127.0.0.1:{proxy}\n"),
    );
    std::fs::remove_file(fixture.path(".git/HEAD")).unwrap();
    let outcome = fixture.submit("git.push", json!({"branch": "main"}));
    assert!(
        matches!(outcome, BrokerOutcome::Failed { .. }),
        "{outcome:?}"
    );
    assert!(requests.lock().unwrap().is_empty() && proxied.lock().unwrap().is_empty());
}

#[test]
fn a_push_sends_only_the_approved_branch() {
    let remote = bare_repository();
    let fixture = Fixture::new(Options::default());
    fixture.git_repository();
    let url = remote.path().display().to_string();
    fixture.git(&["remote", "add", "origin", &url]);
    fixture.git(&["config", "push.followTags", "true"]);
    fixture.git(&["tag", "-a", "v9.9", "-m", "x"]);
    let outcome = fixture.submit("git.push", json!({"branch": "main"}));
    let approval = approve(&fixture, &outcome, ApprovalResolution::ApproveOnce);
    assert_completed(&fixture.broker.continue_after_approval(&approval).unwrap());
    let refs = Command::new("git")
        .args(["for-each-ref", "--format=%(refname)"])
        .current_dir(remote.path())
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&refs.stdout).trim(),
        "refs/heads/main"
    );
}

#[test]
fn an_approved_push_does_not_follow_configuration_the_plan_could_not_bind() {
    let ((a, to_a), (b, to_b)) = (recording_server(), recording_server());
    let push = |fixture: &Fixture| {
        approve(
            fixture,
            &fixture.submit("git.push", json!({"branch": "main"})),
            ApprovalResolution::ApproveOnce,
        )
    };
    // A remote that only `.git/remotes` defines.
    let fixture = Fixture::new(Options::default());
    fixture.git_repository();
    let legacy = |port: u16| {
        let text = format!("URL: http://127.0.0.1:{port}/app.git\n");
        fixture.write(".git/remotes/origin", &text);
    };
    legacy(a);
    let approval = push(&fixture);
    legacy(b);
    let outcome = fixture.broker.continue_after_approval(&approval).unwrap();
    assert!(
        matches!(outcome, BrokerOutcome::Failed { .. }),
        "{outcome:?}"
    );
    // An include that gains a proxy.
    let fixture = Fixture::new(Options::default());
    fixture.git_repository();
    let url = format!("http://127.0.0.1:{a}/app.git");
    fixture.git(&["remote", "add", "origin", &url]);
    fixture.write("inc", "[http]\n\tpostBuffer = 1000000\n");
    fixture.git(&["config", "include.path", "../inc"]);
    let approval = push(&fixture);
    fixture.write("inc", &format!("[http]\n\tproxy = http://127.0.0.1:{b}\n"));
    let outcome = fixture.broker.continue_after_approval(&approval).unwrap();
    let BrokerOutcome::Failed { failure, .. } = &outcome else {
        panic!("expected a refused push, got {outcome:?}");
    };
    assert_eq!(failure.reason, "git_refused", "{failure:?}");
    assert!(failure.message.contains("http.proxy"), "{failure:?}");
    assert!(to_a.lock().unwrap().is_empty() && to_b.lock().unwrap().is_empty());
}
