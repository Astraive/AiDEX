//! How the settings of a drive, which an embedder may keep itself, and the permission mode
//! of a conversation decide together.

mod common;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

#[cfg(unix)]
use aidex_broker::BrokerOutcome;
use aidex_broker::{
    Autonomy, Conversation, ConversationAction, ConversationHost, Origin, PolicySettings,
    Principal, ToolInvocation,
    approvals::{ApprovalCard, ApprovalRecord},
    rules,
};
use aidex_policy::{
    Action, EvaluationContext, HostTrust, ModelLocality, NetworkMode, PrivacyMode, Profile,
    SandboxLevel, Verdict,
};
use aidex_sandbox::Sandbox;
use aidex_tools::{ToolContext, ToolId, ToolPlan};
use common::{Fixture, Options, SESSION, WORKSPACE, assert_denied, id, pending};
use serde_json::{Value, json};

const TIGHTENED: [(Profile, HostTrust); 2] = [
    (Profile::Safe, HostTrust::Known),
    (Profile::Balanced, HostTrust::Untrusted),
];

#[derive(Default)]
struct Host {
    offline: AtomicBool,
}

impl ConversationHost for Host {
    fn network_blocked(&self) -> Option<String> {
        self.offline
            .load(Ordering::SeqCst)
            .then(|| "offline mode is on".to_owned())
    }

    fn planned(&self, _ctx: &ToolContext, _plan: &ToolPlan) -> Result<(), String> {
        Ok(())
    }

    fn waiting(&self, _card: &ApprovalCard, _fingerprint: &str) -> Result<(), String> {
        Ok(())
    }

    fn settled(&self, _record: &ApprovalRecord) -> Result<(), String> {
        Ok(())
    }
}

struct Drive {
    f: Fixture,
    settings: Arc<Mutex<EvaluationContext>>,
    host: Arc<Host>,
}

/// A new drive on a host that runs processes in `sandbox`.
fn drive(sandbox: Sandbox) -> Drive {
    let settings = Arc::new(Mutex::new(PolicySettings::default().context()));
    let f = Fixture::new(Options {
        sandbox,
        conversation_settings: Some(Arc::clone(&settings)),
        ..Options::default()
    });
    Drive {
        f,
        settings,
        host: Arc::new(Host::default()),
    }
}

impl Drive {
    fn new() -> Self {
        drive(Sandbox::new(common::HELPER))
    }

    fn set(&self, profile: Profile, host_trust: HostTrust) {
        let mut settings = self.settings.lock().unwrap();
        settings.profile = profile;
        settings.host_trust = host_trust;
    }

    fn call(&self, mode: Autonomy, tool: &str, input: Value) -> ToolInvocation {
        ToolInvocation::new(
            id(SESSION),
            id(WORKSPACE),
            ToolId::new(tool).unwrap(),
            input,
            Origin::Agent,
        )
        .in_conversation(Conversation::new(mode, "call_stored", self.host.clone()))
    }

    /// Whether the call asks, and whether it must be confined.
    fn decision(&self, mode: Autonomy, tool: &str, input: Value) -> (bool, bool) {
        let decision = self
            .f
            .broker
            .explain(&self.call(mode, tool, input))
            .unwrap()
            .decision;
        assert!(
            !matches!(decision.verdict, Verdict::Deny),
            "{}",
            decision.reason
        );
        (
            matches!(decision.verdict, Verdict::RequireApproval { .. }),
            decision.sandbox >= SandboxLevel::Restricted,
        )
    }

    fn acts(&self, action: Action, locality: Option<ModelLocality>, gated: bool) -> Option<String> {
        self.f
            .broker
            .authorize(&ConversationAction {
                session_id: id(SESSION),
                workspace_id: Some(id(WORKSPACE)),
                autonomy: Autonomy::FullAccess,
                action,
                locality,
                gated,
            })
            .err()
    }
}

fn write() -> Value {
    json!({"path": "file.txt", "content": "new"})
}

/// A command the balanced profile runs confined and the safe one asks about.
fn shell() -> Value {
    json!({"shell": true, "command": "mkdir build"})
}

#[test]
fn the_safe_profile_and_an_untrusted_host_raise_the_level_of_file_writes() {
    let d = Drive::new();
    d.set(Profile::Autonomous, HostTrust::Known);
    for mode in [Autonomy::FullAccess, Autonomy::AutoAcceptEdits] {
        assert_eq!(d.decision(mode, "fs.write", write()), (false, false));
    }
    for (profile, trust) in TIGHTENED {
        d.set(profile, trust);
        for mode in [Autonomy::FullAccess, Autonomy::AutoAcceptEdits] {
            assert_eq!(d.decision(mode, "fs.write", write()), (false, true));
        }
    }
}

#[test]
fn a_conversation_mode_cannot_loosen_the_drive_profile_or_the_reverse() {
    let d = Drive::new();
    d.set(Profile::Autonomous, HostTrust::Known);
    assert_eq!(
        d.decision(Autonomy::FullAccess, "shell.exec", shell()),
        (false, false)
    );
    // An autonomous drive does not remove a supervised conversation's approvals.
    assert!(d.decision(Autonomy::Supervised, "shell.exec", shell()).0);
    // A tight drive holds back what full access alone would not.
    for (profile, trust) in TIGHTENED {
        d.set(profile, trust);
        assert_eq!(
            d.decision(Autonomy::FullAccess, "shell.exec", shell()),
            (true, true)
        );
    }
}

#[test]
fn full_access_on_a_default_drive_needs_no_confinement_from_the_host() {
    let empty = tempfile::tempdir().unwrap();
    // As on a host that cannot confine processes.
    let d = drive(Sandbox::new(empty.path().join("no-such-helper")));
    assert_eq!(
        d.settings.lock().unwrap().profile,
        Profile::Balanced,
        "a new drive's profile"
    );
    for command in [
        shell(),
        json!({"program": "python3", "args": ["x.py"]}),
        json!({"program": "cargo", "args": ["build"]}),
        json!({"program": "curl", "args": ["https://example.com"]}),
    ] {
        assert_eq!(
            d.decision(Autonomy::FullAccess, "shell.exec", command.clone()),
            (false, false),
            "{command}"
        );
    }
    // The other modes still ask for confinement and so are refused there.
    assert!(d.decision(Autonomy::Supervised, "shell.exec", shell()).1);
    // A tighter drive or a host that is not trusted holds full access back.
    for (profile, trust) in [
        (Profile::Safe, HostTrust::Known),
        (Profile::OfflineSecure, HostTrust::Known),
        (Profile::Balanced, HostTrust::Restricted),
        (Profile::Balanced, HostTrust::Untrusted),
    ] {
        d.set(profile, trust);
        assert!(
            d.decision(Autonomy::FullAccess, "shell.exec", shell()).1,
            "{profile:?} {trust:?}"
        );
    }
}

#[test]
fn an_approved_call_is_refused_once_the_drive_settings_tighten() {
    let d = Drive::new();
    let asked =
        d.f.broker
            .submit(d.call(Autonomy::Supervised, "fs.write", write()))
            .unwrap();
    let approval = pending(&asked);
    d.set(Profile::Safe, HostTrust::Known);
    d.f.broker
        .answer_in_conversation(&approval, true, &Principal::LocalUser)
        .unwrap();
    let refused = d.f.broker.continue_in_conversation(&approval).unwrap();
    assert_eq!(assert_denied(&refused), rules::POLICY_CHANGED);
    assert!(!d.f.path("file.txt").exists());
}

#[test]
fn external_runtimes_and_child_agents_follow_the_drive_settings() {
    let d = Drive::new();
    let remote = Some(ModelLocality::Remote);
    let external = || d.acts(Action::ModelInvoke, remote, false);
    let native = || d.acts(Action::ModelInvoke, remote, true);
    let spawn = || d.acts(Action::AgentSpawn, None, false);
    assert_eq!(external(), None);
    assert_eq!(spawn(), None);
    for (profile, trust) in TIGHTENED {
        d.set(profile, trust);
        assert!(external().is_some(), "{profile} {trust}");
        assert!(spawn().is_some(), "{profile} {trust}");
        // The egress gate judges a native provider with its host.
        assert_eq!(native(), None);
    }
    d.set(Profile::Balanced, HostTrust::New);
    let refused = external().unwrap();
    assert!(refused.contains("needs an approval"), "{refused}");
    d.set(Profile::Balanced, HostTrust::Known);
    d.settings.lock().unwrap().privacy = PrivacyMode::LocalOnly;
    assert!(external().unwrap().contains("policy denied"));
}

const MODES: [Autonomy; 4] = [
    Autonomy::Supervised,
    Autonomy::AutoAcceptEdits,
    Autonomy::Auto,
    Autonomy::FullAccess,
];

/// Each way the drive can have networking off.
const NETWORKING_OFF: [&str; 4] = [
    "offline switch",
    "offline mode",
    "air-gapped",
    "offline-secure profile",
];

impl Drive {
    fn turn_networking_off(&self, how: &str) {
        let mut settings = self.settings.lock().unwrap();
        match how {
            "offline switch" => self.host.offline.store(true, Ordering::SeqCst),
            "offline mode" => settings.network_mode = NetworkMode::Offline,
            "air-gapped" => settings.privacy = PrivacyMode::AirGapped,
            _ => settings.profile = Profile::OfflineSecure,
        }
    }

    /// Networking on, with a new drive's settings.
    fn turn_networking_on(&self) {
        self.host.offline.store(false, Ordering::SeqCst);
        *self.settings.lock().unwrap() = PolicySettings::default().context();
    }
}

/// A command nothing says connects is confined while networking is off, in every mode
/// (and so refused where the host cannot confine it).
#[test]
fn commands_are_confined_in_any_mode_while_networking_is_off() {
    let d = Drive::new();
    if !aidex_tools::sandbox_can_contain(d.f.broker.sandbox()) {
        eprintln!("note: `restricted` is unavailable here; skipping");
        return;
    }
    let script = || json!({"program": "python3", "args": ["x.py"]});
    for mode in MODES {
        d.turn_networking_on();
        let confined = d.decision(mode, "shell.exec", script()).1;
        // Only full access leaves a command its network.
        assert_eq!(confined, mode != Autonomy::FullAccess, "{mode:?}");
        for how in NETWORKING_OFF {
            d.turn_networking_on();
            d.turn_networking_off(how);
            assert!(
                d.decision(mode, "shell.exec", script()).1,
                "{mode:?}, {how}"
            );
        }
    }
}

/// A script that connects gets no network in any mode while networking is off, also when
/// it was approved before.
#[cfg(unix)]
#[test]
fn commands_reach_no_network_while_networking_is_off() {
    let d = Drive::new();
    if !aidex_tools::sandbox_can_contain(d.f.broker.sandbox()) {
        eprintln!("note: `restricted` is unavailable here; skipping");
        return;
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    d.f.write(
        "x.py",
        &format!("import socket; socket.create_connection(('127.0.0.1', {port}), 5)\n"),
    );
    let run = |mode, change: &dyn Fn()| {
        let input = json!({"program": "python3", "args": ["x.py"]});
        let outcome =
            d.f.broker
                .submit(d.call(mode, "shell.exec", input))
                .unwrap();
        change();
        match &outcome {
            BrokerOutcome::PendingApproval { approval_id, .. } => {
                d.f.broker
                    .answer_in_conversation(approval_id, true, &Principal::LocalUser)
                    .unwrap();
                d.f.broker.continue_in_conversation(approval_id).unwrap();
            }
            other => common::assert_completed(other),
        }
        listener.accept().is_ok()
    };
    for mode in MODES {
        d.turn_networking_on();
        assert_eq!(run(mode, &|| {}), mode == Autonomy::FullAccess, "{mode:?}");
        for how in NETWORKING_OFF {
            d.turn_networking_on();
            d.turn_networking_off(how);
            assert!(!run(mode, &|| {}), "{mode:?}, {how}");
            // The drive's profile and host trust still decide what is asked.
            for (profile, trust) in TIGHTENED {
                d.set(profile, trust);
                assert!(!run(mode, &|| {}), "{mode:?}, {how}, {profile} {trust}");
            }
            // Turned off while the call waited.
            if mode != Autonomy::FullAccess {
                d.turn_networking_on();
                let off = || d.turn_networking_off(how);
                assert!(!run(mode, &off), "{mode:?}, {how} while waiting");
            }
        }
    }
}

/// Every call has a scratch folder of its own, gone when the call ends.
#[cfg(unix)]
#[test]
fn process_scratch_is_removed_after_success_and_failure() {
    let d = Drive::new();
    d.set(Profile::Autonomous, HostTrust::Known);
    // The fixture keeps other folders and the broker's own files there too.
    let folders = || {
        let mut names: Vec<_> = std::fs::read_dir(&d.f.broker.config().scratch_dir)
            .unwrap()
            .map(Result::unwrap)
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.file_name())
            .collect();
        names.sort();
        names
    };
    let before = folders();
    let run = |input: Value| {
        let call = d.call(Autonomy::FullAccess, "shell.exec", input);
        let outcome = d.f.broker.submit(call).unwrap();
        assert_eq!(folders(), before);
        outcome
    };
    // Read-only entries, as package caches leave them.
    d.f.write(
        "fill-cache.sh",
        "test -d \"$HOME\" && mkdir -p \"$HOME/cache/pkg\" && \
         echo kept > \"$HOME/cache/pkg/file\" && chmod -R a-w \"$HOME/cache\"",
    );
    for (input, code) in [
        (json!({"program": "sh", "args": ["fill-cache.sh"]}), 0),
        (json!({"shell": true, "command": "exit 3"}), 3),
    ] {
        match run(input) {
            BrokerOutcome::Completed { output, .. } => {
                assert_eq!(output.content["exit_code"], code, "{}", output.content);
            }
            other => panic!("expected a finished command, got {other:?}"),
        }
    }
    let missing = run(json!({"program": "aidex-no-such-program"}));
    assert!(
        matches!(missing, BrokerOutcome::Failed { .. }),
        "{missing:?}"
    );
}
