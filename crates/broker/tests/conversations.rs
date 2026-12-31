//! Calls of an encrypted conversation: what its permission mode adds, who learns the
//! details, and who may answer and continue them.

mod common;

use std::{
    fs,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use aidex_broker::{
    ApprovalRefusal, Autonomy, Broker, BrokerError, BrokerOutcome, Conversation,
    ConversationAction, ConversationHost, FailureStage, NO_WORKSPACE, Origin, PolicyChange,
    Principal, ToolInvocation,
    approvals::{ApprovalCard, ApprovalFilter, ApprovalRecord, ApprovalResolution, ApprovalStatus},
    rules,
};
use aidex_core::EntityId;
use aidex_events::{EventKind, RiskLevel};
use aidex_policy::{
    Action, ApprovalScope, ModelLocality, Profile, SandboxLevel, Verdict, classify_network,
};
use aidex_tools::{
    ExecutionPermit, NetworkFacts, PlanFacts, PlanParts, RiskProfile, Tool, ToolContext,
    ToolDescriptor, ToolError, ToolId, ToolOutput, ToolPlan,
};
use common::{Fixture, Options, SESSION, WORKSPACE, assert_completed, assert_denied, id, pending};
use serde_json::{Value, json};

const MODES: [Autonomy; 4] = [
    Autonomy::Supervised,
    Autonomy::AutoAcceptEdits,
    Autonomy::Auto,
    Autonomy::FullAccess,
];

/// Records what the broker tells a conversation.
#[derive(Default)]
struct Host {
    offline: AtomicBool,
    refuse_plans: AtomicBool,
    refuse_waiting: AtomicBool,
    refuse_answers: AtomicBool,
    planned: Mutex<Vec<String>>,
    cards: Mutex<Vec<ApprovalCard>>,
    settled: Mutex<Vec<ApprovalStatus>>,
}

fn refusing(flag: &AtomicBool) -> Result<(), String> {
    if flag.load(Ordering::SeqCst) {
        Err("the run was stopped".into())
    } else {
        Ok(())
    }
}

impl ConversationHost for Host {
    fn network_blocked(&self) -> Option<String> {
        self.offline
            .load(Ordering::SeqCst)
            .then(|| "offline mode is on".to_owned())
    }

    fn planned(&self, _ctx: &ToolContext, plan: &ToolPlan) -> Result<(), String> {
        refusing(&self.refuse_plans)?;
        self.planned
            .lock()
            .unwrap()
            .push(plan.tool_id().to_string());
        Ok(())
    }

    fn waiting(&self, card: &ApprovalCard, _fingerprint: &str) -> Result<(), String> {
        refusing(&self.refuse_waiting)?;
        self.cards.lock().unwrap().push(card.clone());
        Ok(())
    }

    fn settled(&self, record: &ApprovalRecord) -> Result<(), String> {
        self.settled.lock().unwrap().push(record.status());
        refusing(&self.refuse_answers)
    }
}

fn call(host: &Arc<Host>, autonomy: Autonomy, tool: &str, input: Value) -> ToolInvocation {
    ToolInvocation::new(
        id(SESSION),
        id(WORKSPACE),
        ToolId::new(tool).unwrap(),
        input,
        Origin::Agent,
    )
    .in_conversation(Conversation::new(autonomy, "call_stored", host.clone()))
}

fn write(content: &str) -> Value {
    json!({"path": "notes.txt", "content": content})
}

fn approve(f: &Fixture, outcome: &BrokerOutcome) -> BrokerOutcome {
    let approval = pending(outcome);
    f.broker
        .answer_in_conversation(&approval, true, &Principal::LocalUser)
        .unwrap();
    f.broker.continue_in_conversation(&approval).unwrap()
}

fn refusal(error: BrokerError) -> ApprovalRefusal {
    match error {
        BrokerError::Approval { refusal, .. } => refusal,
        other => panic!("expected an approval refusal, got {other}"),
    }
}

#[test]
fn the_permission_mode_adds_approvals_for_single_calls_only() {
    let f = Fixture::new(Options::default());
    f.write("old.txt", "old\n");
    let host = Arc::new(Host::default());
    let edit = write("new");
    let read = json!({"path": "old.txt"});
    let delete = json!({"path": "old.txt"});
    for (tool, input, asking) in [
        ("fs.read", &read, [false, false, false, false]),
        ("fs.write", &edit, [true, false, true, false]),
        ("fs.delete", &delete, [true, true, true, true]),
    ] {
        for (mode, asks) in MODES.into_iter().zip(asking) {
            let explained = f
                .broker
                .explain(&call(&host, mode, tool, input.clone()))
                .unwrap();
            match explained.decision.verdict {
                Verdict::RequireApproval { scope_options, .. } => {
                    assert!(asks, "{tool} in {mode:?}");
                    assert_eq!(scope_options, [ApprovalScope::Once]);
                }
                Verdict::Allow | Verdict::Sandbox { .. } => assert!(!asks, "{tool} in {mode:?}"),
                other => panic!("{tool} in {mode:?}: {other:?}"),
            }
        }
    }
    // The same write needs no approval from any other caller.
    assert_completed(&f.submit("fs.write", edit));
}

#[test]
fn a_session_grant_never_answers_for_a_conversation() {
    let f = Fixture::new(Options::default().document(
        "ask.toml",
        "schema_version=1\nscope=\"global\"\n[[rules]]\nid=\"ask\"\naction=\"fs.write\"\n\
         verdict=\"require_approval\"\napproval_scopes=[\"once\",\"session\"]\n",
    ));
    let granted = pending(&f.submit("fs.write", write("one")));
    f.broker
        .resolve_approval(
            &granted,
            ApprovalResolution::ApproveSession,
            &Principal::LocalUser,
        )
        .unwrap();
    assert_completed(&f.broker.continue_after_approval(&granted).unwrap());
    assert_completed(&f.submit("fs.write", write("two")));
    let host = Arc::new(Host::default());
    let asked = f
        .broker
        .submit(call(&host, Autonomy::FullAccess, "fs.write", write("two")))
        .unwrap();
    let approval = pending(&asked);
    let BrokerOutcome::PendingApproval { card, .. } = &asked else {
        unreachable!()
    };
    assert_eq!(card.scope_options, [ApprovalScope::Once]);
    f.broker
        .answer_in_conversation(&approval, true, &Principal::LocalUser)
        .unwrap();
    assert_completed(&f.broker.continue_in_conversation(&approval).unwrap());
    // And approving one call approves no later one.
    pending(
        &f.broker
            .submit(call(&host, Autonomy::FullAccess, "fs.write", write("two")))
            .unwrap(),
    );
}

#[test]
fn only_the_conversation_learns_what_a_call_does() {
    let f = Fixture::new(Options::default());
    let host = Arc::new(Host::default());
    let asked = f
        .broker
        .submit(call(
            &host,
            Autonomy::Supervised,
            "fs.write",
            write("PRIVATE_CONTENT"),
        ))
        .unwrap();
    // The conversation gets the whole card, before the request is announced.
    let card = host.cards.lock().unwrap().remove(0);
    assert_eq!(card.targets, ["notes.txt"]);
    let diff = serde_json::to_string(&card.diff_preview).unwrap();
    assert!(diff.contains("PRIVATE_CONTENT"), "{diff}");
    // The record says who asks for which tool, how risky it is, and until when.
    let record = f.broker.approval(&pending(&asked)).unwrap();
    assert_eq!(record.card.tool_id, "fs.write");
    assert_eq!(record.card.risk, card.risk);
    assert_eq!(record.card.workspace_id, id(WORKSPACE));
    assert_eq!(record.card.expires_at, card.expires_at);
    let stored = serde_json::to_string(&record).unwrap();
    assert!(!stored.contains("PRIVATE_CONTENT") && !stored.contains("notes.txt"));

    assert_completed(&approve(&f, &asked));
    assert_eq!(
        fs::read_to_string(f.path("notes.txt")).unwrap(),
        "PRIVATE_CONTENT"
    );
    // A failure's text is private too.
    let failed = f
        .broker
        .submit(call(
            &host,
            Autonomy::Supervised,
            "fs.patch",
            json!({"path": "notes.txt", "edits": [{"old": "PRIVATE_EDIT", "new": "x"}]}),
        ))
        .unwrap();
    assert!(matches!(failed, BrokerOutcome::Failed { .. }), "{failed:?}");
    let events = f.event_text();
    assert!(!events.contains("PRIVATE_"), "{events}");
    // Every event of the calls names the stored call.
    for envelope in f.events.events() {
        let wire = serde_json::to_value(&envelope.event).unwrap();
        let kind = wire["type"].as_str().unwrap();
        if kind.starts_with("tool.") || kind.starts_with("approval.") {
            assert_eq!(wire["data"]["stored_call_id"], "call_stored", "{wire}");
        }
    }
}

#[test]
fn a_request_is_answered_and_continued_in_its_conversation_only() {
    let f = Fixture::new(Options::default());
    let host = Arc::new(Host::default());
    let asked = f
        .broker
        .submit(call(&host, Autonomy::Supervised, "fs.write", write("new")))
        .unwrap();
    let approval = pending(&asked);
    assert!(f.broker.in_conversation(&approval));
    for resolution in [ApprovalResolution::ApproveOnce, ApprovalResolution::Deny] {
        let refused = f
            .broker
            .resolve_approval(&approval, resolution, &Principal::LocalUser)
            .unwrap_err();
        assert_eq!(refusal(refused), ApprovalRefusal::InConversation);
    }
    f.broker
        .answer_in_conversation(&approval, true, &Principal::LocalUser)
        .unwrap();
    let refused = f.broker.continue_after_approval(&approval).unwrap_err();
    assert_eq!(refusal(refused), ApprovalRefusal::InConversation);
    assert!(!f.path("notes.txt").exists());
    assert_completed(&f.broker.continue_in_conversation(&approval).unwrap());
    // Once only.
    assert!(f.broker.continue_in_conversation(&approval).is_err());
    assert_eq!(*host.settled.lock().unwrap(), [ApprovalStatus::Approved]);
    assert_eq!(*host.planned.lock().unwrap(), ["fs.write", "fs.write"]);
}

#[test]
fn the_conversation_hears_how_every_request_ended() {
    let f = Fixture::new(Options::default());
    let ask = |host: &Arc<Host>| {
        pending(
            &f.broker
                .submit(call(host, Autonomy::Supervised, "fs.write", write("new")))
                .unwrap(),
        )
    };
    let user = Principal::LocalUser;
    type End<'a> = &'a dyn Fn(&Fixture, &EntityId);
    let ended: [(ApprovalStatus, End<'_>); 5] = [
        (ApprovalStatus::Denied, &|f, id| {
            f.broker.answer_in_conversation(id, false, &user).unwrap();
        }),
        (ApprovalStatus::Cancelled, &|f, id| {
            f.broker.cancel_approval(id, "the run ended").unwrap();
        }),
        (ApprovalStatus::Revoked, &|f, id| {
            f.broker.revoke_approval(id, &user, None).unwrap();
        }),
        (ApprovalStatus::Expired, &|f, _| {
            f.clock.advance_millis(48 * 60 * 60 * 1000);
            f.broker.expire_due().unwrap();
        }),
        (ApprovalStatus::Cancelled, &|f, _| {
            f.broker.emergency_stop("test", &user).unwrap();
        }),
    ];
    for (status, end) in ended {
        let host = Arc::new(Host::default());
        let approval = ask(&host);
        let before = f.names().len();
        end(&f, &approval);
        assert_eq!(*host.settled.lock().unwrap(), [status]);
        assert_eq!(f.broker.approval(&approval).unwrap().status(), status);
        // Nothing holds the call any more, and its record says that it is over.
        assert!(!f.broker.in_conversation(&approval));
        assert!(f.names()[before..].contains(&"tool.denied"), "{status}");
        assert!(f.broker.continue_in_conversation(&approval).is_err());
    }
    assert!(!f.path("notes.txt").exists());
}

#[test]
fn an_event_that_cannot_be_recorded_leaves_no_other_request_behind() {
    let f = Fixture::new(Options::default());
    let user = Principal::LocalUser;
    type End<'a> = &'a dyn Fn(&Fixture) -> Result<(), BrokerError>;
    let expire: End<'_> = &|f| {
        f.clock.advance_millis(48 * 60 * 60 * 1000);
        f.broker.expire_due().map(|_| ())
    };
    let cancel: End<'_> = &|f| f.broker.cancel_session(&id(SESSION), &user).map(|_| ());
    for (event, approved, status, end) in [
        ("approval.expired", false, ApprovalStatus::Expired, expire),
        (
            "approval.cancelled",
            false,
            ApprovalStatus::Cancelled,
            cancel,
        ),
        ("approval.revoked", true, ApprovalStatus::Revoked, cancel),
    ] {
        let asked: Vec<_> = (0..3)
            .map(|_| {
                let host = Arc::new(Host::default());
                let call = call(&host, Autonomy::Supervised, "fs.write", write("new"));
                let approval = pending(&f.broker.submit(call).unwrap());
                if approved {
                    f.broker
                        .answer_in_conversation(&approval, true, &user)
                        .unwrap();
                }
                (host, approval)
            })
            .collect();
        f.refuse_event(event);
        assert!(matches!(end(&f), Err(BrokerError::Audit { .. })), "{event}");
        for (host, approval) in &asked {
            assert_eq!(host.settled.lock().unwrap().last(), Some(&status));
            assert_eq!(f.broker.approval(approval).unwrap().status(), status);
            assert!(!f.broker.in_conversation(approval));
        }
        let recorded = f.names().iter().filter(|name| **name == event).count();
        assert_eq!(recorded, 2, "{event}");
    }
    assert!(!f.path("notes.txt").exists());
}

#[test]
fn an_approval_the_conversation_cannot_record_is_taken_back() {
    let f = Fixture::new(Options::default());
    let host = Arc::new(Host::default());
    let approval = pending(
        &f.broker
            .submit(call(&host, Autonomy::Supervised, "fs.write", write("new")))
            .unwrap(),
    );
    host.refuse_answers.store(true, Ordering::SeqCst);
    let refused = f
        .broker
        .answer_in_conversation(&approval, true, &Principal::LocalUser)
        .unwrap_err();
    assert_eq!(refusal(refused), ApprovalRefusal::Cancelled);
    assert_eq!(
        f.broker.approval(&approval).unwrap().status(),
        ApprovalStatus::Revoked
    );
    assert!(f.broker.continue_in_conversation(&approval).is_err());
    assert!(!f.names().contains(&"approval.approved"));
    assert!(!f.path("notes.txt").exists());
}

#[test]
fn a_stopped_conversation_asks_and_runs_nothing() {
    let f = Fixture::new(Options::default());
    let host = Arc::new(Host::default());
    host.refuse_waiting.store(true, Ordering::SeqCst);
    let refused = f
        .broker
        .submit(call(&host, Autonomy::Supervised, "fs.write", write("new")))
        .unwrap();
    assert_eq!(assert_denied(&refused), rules::HOST);
    assert!(!f.names().contains(&"approval.created"));
    assert!(
        f.broker
            .list_approvals(&ApprovalFilter::pending())
            .unwrap()
            .is_empty()
    );
    host.refuse_plans.store(true, Ordering::SeqCst);
    let refused = f
        .broker
        .submit(call(&host, Autonomy::FullAccess, "fs.write", write("new")))
        .unwrap();
    assert_eq!(assert_denied(&refused), rules::HOST);
    assert!(!f.path("notes.txt").exists());
}

#[test]
fn a_change_of_policy_or_settings_while_a_call_waits_refuses_it() {
    let changes: [&dyn Fn(&Fixture); 3] = [
        &|f| {
            // Nothing this rule says concerns the call.
            fs::write(
                f.state.path().join("policies/other.toml"),
                "schema_version=1\nscope=\"global\"\n[[rules]]\nid=\"other\"\n\
                 action=\"git.push\"\nverdict=\"deny\"\n",
            )
            .unwrap();
        },
        &|f| {
            f.write(
                ".aidex/rules.toml",
                "schema_version=1\n[agent]\nnever_modify=[\"other/**\"]\n",
            );
        },
        &|f| {
            f.broker
                .change_policy(PolicyChange::Profile(Profile::Safe), &Principal::LocalUser)
                .unwrap();
        },
    ];
    for change in changes {
        let f = Fixture::new(Options::default());
        let host = Arc::new(Host::default());
        let asked = f
            .broker
            .submit(call(&host, Autonomy::Supervised, "fs.write", write("new")))
            .unwrap();
        change(&f);
        assert_eq!(assert_denied(&approve(&f, &asked)), rules::POLICY_CHANGED);
        assert!(!f.path("notes.txt").exists());
    }
}

#[test]
fn policy_documents_are_read_for_every_call() {
    let f = Fixture::new(Options::default());
    let host = Arc::new(Host::default());
    let submit = || {
        f.broker
            .submit(call(&host, Autonomy::FullAccess, "fs.write", write("new")))
            .unwrap()
    };
    assert_completed(&submit());
    let rule = f.state.path().join("policies/deny.toml");
    fs::write(
        &rule,
        "schema_version=1\nscope=\"global\"\n[[rules]]\nid=\"no-writes\"\naction=\"fs.write\"\n\
         verdict=\"deny\"\n",
    )
    .unwrap();
    assert!(assert_denied(&submit()).contains("no-writes"));
    // A document that cannot be read denies everything.
    fs::write(&rule, "schema_version = ").unwrap();
    assert_eq!(assert_denied(&submit()), "broker:policy:documents");
}

#[test]
fn a_rate_limited_tool_is_refused_in_a_conversation() {
    let f = Fixture::new(Options::default().document(
        "limit.toml",
        "schema_version=1\nscope=\"global\"\n[[rules]]\nid=\"limit\"\naction=\"fs.write\"\n\
         verdict=\"rate_limit\"\nrate_max=5\nrate_per_secs=60\n",
    ));
    let host = Arc::new(Host::default());
    let refused = f
        .broker
        .submit(call(&host, Autonomy::FullAccess, "fs.write", write("new")))
        .unwrap();
    assert_eq!(assert_denied(&refused), rules::RATE_LIMITED);
    assert!(!f.path("notes.txt").exists());
}

#[test]
fn nothing_reaches_the_network_while_it_is_off() {
    let f = Fixture::new(Options::default());
    let host = Arc::new(Host::default());
    let fetch = json!({"shell": true, "command": "curl https://example.com/file"});
    let asked = f.broker.submit(call(
        &host,
        Autonomy::Supervised,
        "shell.exec",
        fetch.clone(),
    ));
    host.offline.store(true, Ordering::SeqCst);
    let refused = f
        .broker
        .submit(call(&host, Autonomy::FullAccess, "shell.exec", fetch))
        .unwrap();
    assert_eq!(assert_denied(&refused), rules::NETWORK_OFF);
    // A request asked about before it went off is refused as well.
    if let Ok(asked @ BrokerOutcome::PendingApproval { .. }) = asked {
        assert_eq!(assert_denied(&approve(&f, &asked)), rules::NETWORK_OFF);
    }
    // A command nobody can tell the need for a network from runs without one, where
    // the host can take it away.
    let quiet = json!({"program": "git", "args": ["--version"]});
    let explained = f
        .broker
        .explain(&call(&host, Autonomy::FullAccess, "shell.exec", quiet))
        .unwrap();
    assert_eq!(
        explained.decision.sandbox >= SandboxLevel::Restricted,
        aidex_tools::sandbox_can_contain(f.broker.sandbox())
    );
}

#[test]
fn a_planning_error_about_an_unreadable_file_tells_nothing() {
    let f = Fixture::new(Options::default().document(
        "deny.toml",
        "schema_version=1\nscope=\"global\"\n[[rules]]\nid=\"hidden\"\naction=\"fs.read\"\n\
         verdict=\"deny\"\nwhen={paths=[\"hidden.txt\"]}\n",
    ));
    let host = Arc::new(Host::default());
    f.write("hidden.txt", "TOKEN=b42\n");
    f.write(".env", "KEY=sk-zzz\n");
    f.write("open.txt", "hello\n");
    let patch = |path: &str| {
        let edits = json!([{"old": "guess", "new": "x"}]);
        f.broker
            .submit(call(
                &host,
                Autonomy::FullAccess,
                "fs.patch",
                json!({"path": path, "edits": edits}),
            ))
            .unwrap()
    };
    let refused = assert_denied(&patch("hidden.txt"));
    assert!(refused.contains("hidden"), "{refused}");
    let supervised = f
        .broker
        .submit(call(
            &host,
            Autonomy::Supervised,
            "fs.patch",
            json!({"path": ".env", "edits": [{"old": "guess", "new": "x"}]}),
        ))
        .unwrap();
    assert_eq!(assert_denied(&supervised), rules::PROTECTED_PATH);
    // The agent may read this one, so it learns what to correct.
    let BrokerOutcome::Failed { failure, .. } = patch("open.txt") else {
        panic!("the patch cannot apply")
    };
    assert_eq!(failure.stage, FailureStage::Correctable);
    assert_eq!(failure.reason, "patch_failed");
}

#[test]
fn an_agent_deletes_single_files_only() {
    let f = Fixture::new(Options::default());
    let host = Arc::new(Host::default());
    f.write("folder/file.txt", "x");
    let delete = |input: Value| {
        f.broker
            .submit(call(&host, Autonomy::FullAccess, "fs.delete", input))
            .unwrap()
    };
    let refused = delete(json!({"path": "folder", "recursive": true}));
    assert_eq!(assert_denied(&refused), rules::DELETE);
    for (path, reason) in [("folder", "wrong_kind"), ("missing.txt", "not_found")] {
        let BrokerOutcome::Failed { failure, .. } = delete(json!({"path": path})) else {
            panic!("{path} cannot be deleted")
        };
        assert_eq!(failure.reason, reason);
        assert_eq!(failure.stage, FailureStage::Correctable);
    }
    let BrokerOutcome::Failed { failure, .. } = delete(json!({"path": "../outside"})) else {
        panic!("a path outside the workspace is no plan")
    };
    assert_eq!(failure.stage, FailureStage::Refused);
    assert!(f.path("folder/file.txt").exists());
}

/// Where the host cannot confine a command, nobody is asked to approve one. A command of a
/// conversation is kept off the network, so confining its files alone is not enough, not even
/// for one that needs the network.
#[cfg(target_os = "linux")]
#[test]
fn a_command_that_cannot_be_confined_is_refused_without_asking() {
    let commands = [
        json!({"program": "git", "args": ["--version"]}),
        json!({"shell": true, "command": "git --version || curl https://example.invalid/"}),
    ];
    for sandbox in [common::unrestricted_sandbox, common::files_only_sandbox] {
        let helper = tempfile::tempdir().unwrap();
        let f = Fixture::new(Options {
            sandbox: sandbox(helper.path()),
            ..Options::default()
        });
        let host = Arc::new(Host::default());
        for (mode, command) in MODES
            .into_iter()
            .flat_map(|mode| commands.iter().map(move |command| (mode, command)))
        {
            let outcome = f
                .broker
                .submit(call(&host, mode, "shell.exec", command.clone()))
                .unwrap();
            if mode == Autonomy::FullAccess {
                assert_completed(&outcome);
            } else {
                assert_eq!(assert_denied(&outcome), rules::SANDBOX_UNAVAILABLE);
            }
        }
        assert!(host.cards.lock().unwrap().is_empty());
    }
}

/// Outside a conversation a command that needs the network gets it, so a host that can only
/// confine its files still runs it.
#[cfg(target_os = "linux")]
#[test]
fn a_networked_command_outside_a_conversation_runs_with_its_files_confined() {
    if !aidex_sandbox::Sandbox::new(common::HELPER)
        .capabilities()
        .supports_baseline(aidex_sandbox::SandboxLevel::Restricted)
    {
        eprintln!("skipped: this kernel cannot confine files");
        return;
    }
    let helper = tempfile::tempdir().unwrap();
    let f = Fixture::new(Options {
        sandbox: common::files_only_sandbox(helper.path()),
        ..Options::default()
    });
    let command = "git --version || curl https://example.invalid/";
    assert_completed(&f.submit("shell.exec", json!({"shell": true, "command": command})));
    let level = f
        .events
        .events()
        .iter()
        .find_map(|event| match event.event {
            EventKind::ProcessStarted { sandbox_level, .. } => Some(sandbox_level),
            _ => None,
        });
    assert_eq!(level, Some(aidex_events::SandboxLevel::Restricted));
}

/// A tool only conversations have.
struct Extension {
    descriptor: ToolDescriptor,
    /// Reaches `https://example.com`.
    web: bool,
}

impl Extension {
    fn tool(name: &str, action: Action) -> Box<dyn Tool> {
        let web = action == Action::NetworkRequest;
        let risk = RiskProfile {
            network: web,
            ..RiskProfile::read_only(action)
        };
        let schema =
            |field: &str| json!({"type": "object", "properties": {field: {"type": "string"}}});
        let descriptor = ToolDescriptor {
            id: ToolId::new(name).unwrap(),
            version: 1,
            description: "fixture".into(),
            input_schema: schema("topic"),
            output_schema: schema("text"),
            risk,
            capabilities: Vec::new(),
        };
        Box::new(Self { descriptor, web })
    }
}

impl Tool for Extension {
    fn descriptor(&self) -> &ToolDescriptor {
        &self.descriptor
    }

    fn plan(&self, ctx: &ToolContext, input: Value) -> Result<ToolPlan, ToolError> {
        let network = self.web.then(|| NetworkFacts {
            targets: vec![classify_network("example.com", 443).unwrap()],
            unresolved: Vec::new(),
        });
        let facts = PlanFacts {
            network,
            ..PlanFacts::default()
        };
        ToolPlan::new(
            ctx,
            &self.descriptor,
            PlanParts::new(input, "fixture call")
                .with_facts(facts)
                .with_risk(RiskLevel::Medium),
        )
    }

    fn execute(
        &self,
        _ctx: &ToolContext,
        plan: &ToolPlan,
        _permit: &ExecutionPermit,
    ) -> Result<ToolOutput, ToolError> {
        ToolOutput::typed("done", &json!({"text": plan.input()["topic"]}))
    }
}

fn with_extensions(options: Options) -> Fixture {
    Fixture::new(Options {
        conversation_tools: vec![
            Extension::tool("skill.load", Action::FsRead),
            Extension::tool("notes.read", Action::FsRead),
            Extension::tool("mcp.call", Action::McpCall),
            Extension::tool("web.fetch", Action::NetworkRequest),
        ],
        ..options
    })
}

fn chat(host: &Arc<Host>, tool: &str, ask: bool) -> ToolInvocation {
    let mut invocation = call(host, Autonomy::FullAccess, tool, json!({"topic": "rust"}));
    invocation.workspace_id = id(NO_WORKSPACE);
    let conversation = invocation.conversation.take().unwrap().asking(ask);
    invocation.in_conversation(conversation)
}

#[test]
fn the_tools_of_conversations_exist_for_them_only() {
    let f = with_extensions(Options::default());
    let host = Arc::new(Host::default());
    // A chat without a workspace can use them, and only them.
    for tool in ["skill.load", "mcp.call"] {
        assert_completed(&f.broker.submit(chat(&host, tool, false)).unwrap());
    }
    let read = f.broker.submit(chat(&host, "fs.read", false));
    assert!(
        matches!(read, Err(BrokerError::Workspace { .. })),
        "{read:?}"
    );
    for tool in f.broker.tools() {
        assert!(!["skill.load", "mcp.call", "web.fetch"].contains(&tool.id.as_str()));
    }
    let outside = common::agent_call("skill.load", json!({"topic": "rust"}));
    assert!(matches!(
        f.broker.submit(outside),
        Err(BrokerError::UnknownTool(_))
    ));
    // Only skills need no policy action; any other call without facts is refused.
    let refused = f.broker.submit(chat(&host, "notes.read", false)).unwrap();
    assert!(assert_denied(&refused).contains("incomplete"));
}

#[test]
fn a_conversation_can_ask_before_one_of_its_own_tools() {
    let f = with_extensions(Options::default());
    let host = Arc::new(Host::default());
    let asked = f.broker.submit(chat(&host, "mcp.call", true)).unwrap();
    // Nothing else says what the server is sent, so the card does, and its record does not.
    assert_eq!(
        host.cards.lock().unwrap()[0].arguments.as_deref(),
        Some(r#"{"topic":"rust"}"#)
    );
    let record = f.broker.approval(&pending(&asked)).unwrap();
    assert_eq!(record.card.arguments, None);
    assert_completed(&approve(&f, &asked));
}

#[test]
fn full_access_does_not_loosen_what_a_server_or_the_web_is_allowed() {
    // The safe profile asks before a server call; full access keeps it asking.
    let f = with_extensions(Options::profile(Profile::Safe));
    let host = Arc::new(Host::default());
    pending(&f.broker.submit(chat(&host, "mcp.call", false)).unwrap());
    // A web request cannot wait for an answer, so nobody is asked.
    let f = with_extensions(Options::default().document(
        "ask.toml",
        "schema_version=1\nscope=\"global\"\n[[rules]]\nid=\"ask\"\naction=\"network.request\"\n\
         verdict=\"require_approval\"\n",
    ));
    let refused = f.broker.submit(chat(&host, "web.fetch", false)).unwrap();
    assert_eq!(assert_denied(&refused), rules::NETWORK_APPROVAL);
}

#[test]
fn arguments_that_cannot_be_read_are_recorded_as_one_failed_call() {
    let f = Fixture::new(Options::default());
    let host = Arc::new(Host::default());
    let invocation = call(&host, Autonomy::Supervised, "fs.write", Value::Null);
    let BrokerOutcome::Failed { failure, .. } = f
        .broker
        .reject(&invocation, "tool arguments are not valid JSON")
        .unwrap()
    else {
        panic!("nothing ran")
    };
    assert_eq!(failure.reason, "invalid_input");
    assert_eq!(failure.stage, FailureStage::Correctable);
    assert_eq!(f.names(), ["tool.requested", "tool.failed"]);
}

#[test]
fn a_conversation_acts_within_the_drives_policy() {
    let f = Fixture::new(Options::default());
    let action = |action, locality, gated| ConversationAction {
        session_id: id(SESSION),
        workspace_id: Some(id(WORKSPACE)),
        autonomy: Autonomy::Supervised,
        action,
        locality,
        gated,
    };
    let local = Some(ModelLocality::Local);
    f.broker
        .authorize(&action(Action::AgentSpawn, None, false))
        .unwrap();
    f.broker
        .authorize(&action(Action::ModelInvoke, local, true))
        .unwrap();
    fs::write(
        f.state.path().join("policies/deny.toml"),
        "schema_version=1\nscope=\"global\"\n[[rules]]\nid=\"no-models\"\n\
         action=\"model.invoke\"\nverdict=\"deny\"\n",
    )
    .unwrap();
    let refused = f
        .broker
        .authorize(&action(Action::ModelInvoke, local, true))
        .unwrap_err();
    assert!(refused.starts_with("policy denied: "), "{refused}");
    // Nothing recorded: neither is a tool call.
    assert!(f.names().is_empty());
}

#[test]
fn a_call_stopped_right_before_it_starts_is_recorded_once_and_runs_nothing() {
    /// Stops everything once the call is planned, when it only waits to start.
    struct Stopping(Arc<Broker>);
    impl ConversationHost for Stopping {
        fn network_blocked(&self) -> Option<String> {
            None
        }
        fn planned(&self, _ctx: &ToolContext, _plan: &ToolPlan) -> Result<(), String> {
            let stopped = self.0.emergency_stop("fixture", &Principal::LocalUser);
            stopped.map(|_| ()).map_err(|error| error.to_string())
        }
        fn waiting(&self, _card: &ApprovalCard, _fingerprint: &str) -> Result<(), String> {
            panic!("nothing asks")
        }
        fn settled(&self, _record: &ApprovalRecord) -> Result<(), String> {
            panic!("nothing asked")
        }
    }
    let f = Fixture::new(Options::default());
    let host = Arc::new(Stopping(Arc::clone(&f.broker)));
    let mut invocation = call(
        &Arc::new(Host::default()),
        Autonomy::FullAccess,
        "fs.write",
        write("late"),
    );
    invocation.conversation = Some(Conversation::new(Autonomy::FullAccess, "call_stored", host));
    let BrokerOutcome::Failed { failure, .. } = f.broker.submit(invocation).unwrap() else {
        panic!("the stop wins")
    };
    assert_eq!(failure.reason, "cancelled");
    assert!(!f.path("notes.txt").exists());
    let names = f.names();
    let count = |name: &str| names.iter().filter(|found| **found == name).count();
    let counts = ["tool.requested", "tool.started", "tool.failed"].map(count);
    assert_eq!(counts, [1, 0, 1], "{names:?}");
}

#[test]
fn a_conversation_does_nothing_during_an_emergency_stop() {
    let f = Fixture::new(Options::default());
    let user = Principal::LocalUser;
    let allowed = || {
        [
            (Action::AgentSpawn, None),
            (Action::ModelInvoke, Some(ModelLocality::Local)),
            (Action::ModelInvoke, Some(ModelLocality::Remote)),
        ]
        .map(|(action, locality)| {
            f.broker.authorize(&ConversationAction {
                session_id: id(SESSION),
                workspace_id: None,
                autonomy: Autonomy::FullAccess,
                action,
                locality,
                gated: true,
            })
        })
    };
    assert!(allowed().iter().all(Result::is_ok));
    f.broker.emergency_stop("fixture", &user).unwrap();
    for refused in allowed() {
        let reason = refused.unwrap_err();
        assert!(reason.contains("emergency stop is in effect"), "{reason}");
    }
    f.broker.resume_operations(&user).unwrap();
    assert!(allowed().iter().all(Result::is_ok));
}

#[test]
fn a_conversation_reads_its_own_context_silently_and_only_what_its_agent_may_read() {
    let f = Fixture::new(Options::default());
    let host = Arc::new(Host::default());
    f.write("AGENTS.md", "rules\n");
    f.write(".env", "KEY=1\n");
    let read = |tool: &str, path: &str| {
        let input = json!({"path": path});
        f.broker
            .read_for_conversation(&call(&host, Autonomy::Supervised, tool, input))
    };
    assert_eq!(
        read("fs.read", "AGENTS.md").unwrap().content["content"],
        "rules\n"
    );
    assert!(read("fs.read", ".env").is_err());
    assert!(read("fs.delete", "AGENTS.md").is_err());
    assert!(f.names().is_empty());
    assert!(host.cards.lock().unwrap().is_empty());
}

#[test]
fn only_the_user_puts_a_file_back_and_the_policy_still_holds() {
    let f = Fixture::new(Options::default());
    let host = Arc::new(Host::default());
    let undo = id("checkpoint_1");
    let mut invocation = call(&host, Autonomy::Supervised, "fs.write", write("before"));
    assert!(f.broker.restore_for_user(&invocation, &undo).is_err());
    invocation.origin = Origin::User;
    assert_completed(&f.broker.restore_for_user(&invocation, &undo).unwrap());
    assert_eq!(fs::read_to_string(f.path("notes.txt")).unwrap(), "before");
    fs::write(
        f.state.path().join("policies/deny.toml"),
        "schema_version=1\nscope=\"global\"\n[[rules]]\nid=\"no-writes\"\naction=\"fs.write\"\n\
         verdict=\"deny\"\n",
    )
    .unwrap();
    invocation.input = write("again");
    let refused = f.broker.restore_for_user(&invocation, &undo).unwrap();
    assert!(assert_denied(&refused).contains("no-writes"));
    invocation.tool_id = ToolId::new("shell.exec").unwrap();
    assert!(f.broker.restore_for_user(&invocation, &undo).is_err());
}

#[test]
fn looking_at_a_workspace_changes_and_records_nothing() {
    let f = Fixture::new(Options::default());
    f.write("notes.txt", "hello\n");
    let look = |tool: &str, input: Value| {
        f.broker
            .inspect(&id(WORKSPACE), &ToolId::new(tool).unwrap(), input)
    };
    let read = look("fs.read", json!({"path": "notes.txt"})).unwrap();
    assert_eq!(read.content["content"], "hello\n");
    let refused = look("fs.write", write("changed")).unwrap_err();
    assert_eq!(refused.reason(), "permit_rejected");
    assert_eq!(fs::read_to_string(f.path("notes.txt")).unwrap(), "hello\n");
    assert!(f.names().is_empty());
}

#[test]
fn a_workspace_can_still_be_looked_at_after_an_emergency_stop() {
    let f = Fixture::new(Options::default());
    f.git_repository();
    let look = || {
        let status = ToolId::new("git.status").unwrap();
        f.broker.inspect(&id(WORKSPACE), &status, json!({}))
    };
    look().unwrap();
    f.broker
        .emergency_stop("fixture", &Principal::LocalUser)
        .unwrap();
    // The user sees what the agent did; no call runs.
    look().unwrap();
    let host = Arc::new(Host::default());
    let refused = f
        .broker
        .submit(call(&host, Autonomy::FullAccess, "git.status", json!({})));
    assert!(
        matches!(refused, Err(BrokerError::Stopped { .. })),
        "{refused:?}"
    );
    // The end of the daemon ends this too.
    f.broker.shutdown_processes(false);
    look().unwrap_err();
}

#[test]
fn a_sweep_removes_what_a_killed_run_left_and_nothing_else() {
    let f = Fixture::new(Options::default());
    let earlier = f.state.path().join("earlier");
    for folder in ["run_01ARZ3NDEKTSV4RRFFQ69G5FAV", "earlier/call_left"] {
        fs::create_dir_all(f.state.path().join(folder)).unwrap();
    }
    f.broker
        .sweep_scratch(std::slice::from_ref(&earlier))
        .wait();
    assert!(
        !f.state
            .path()
            .join("run_01ARZ3NDEKTSV4RRFFQ69G5FAV")
            .exists()
    );
    assert!(!earlier.join("call_left").exists());
    assert!(f.state.path().join("policies").is_dir());
    assert!(f.broker.approvals().path().is_file());
}

#[test]
fn cancelling_conversations_ends_their_commands_and_no_others() {
    if !cfg!(unix) {
        return;
    }
    let f = Fixture::new(Options::default());
    let host = Arc::new(Host::default());
    let sleep = json!({"program": "sleep", "args": ["600"]});
    let own = aidex_tools::CancelToken::new();
    let other = aidex_tools::CancelToken::new();
    std::thread::scope(|scope| {
        let conversation = scope.spawn(|| {
            f.broker.submit(
                call(&host, Autonomy::FullAccess, "shell.exec", sleep.clone())
                    .with_cancel(own.clone()),
            )
        });
        let caller = scope.spawn(|| {
            f.broker
                .submit(common::agent_call("shell.exec", sleep.clone()).with_cancel(other.clone()))
        });
        let started = || {
            f.names()
                .iter()
                .filter(|name| **name == "process.started")
                .count()
        };
        // The other caller's command may need confinement this host does not have.
        let expected = if aidex_tools::sandbox_can_contain(f.broker.sandbox()) {
            2
        } else {
            1
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while started() < expected {
            assert!(std::time::Instant::now() < deadline, "{:?}", f.names());
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(f.broker.cancel_conversations(Duration::from_secs(60)));
        assert!(matches!(
            conversation.join().unwrap().unwrap(),
            BrokerOutcome::Failed { .. } | BrokerOutcome::Completed { .. }
        ));
        assert!(own.is_cancelled() && !other.is_cancelled());
        other.cancel();
        caller.join().unwrap().unwrap();
    });
    let requested = f
        .events
        .events()
        .iter()
        .filter(|envelope| matches!(envelope.event, EventKind::ToolRequested { .. }))
        .count();
    assert_eq!(requested, 2);
}
