//! What the native agent may do, and when it asks, for every tool, permission mode, and
//! drive setting ([`TABLE`]), next to what the harness decided before it used the shared
//! broker. Where the two differ, the broker must be the stricter one.
use aidex_broker::{Broker, BrokerConfig, approvals::ApprovalFilter};
use aidex_core::CancelToken;
use aidex_events::{EventKind, EventSink, MemoryEventSink, SandboxLevel};
use aidex_harness::{
    ConversationTools, ExtensionError, Extensions, McpOutput, McpTool, McpToolset, NativeEngine,
    NetworkState, SkillEntry, SkillText, SkillTrust, WebHit, WebPage, WebStatus,
};
use aidex_native_sessions::{
    ArtifactKind, Mode, NewArtifact, PermissionMode, Run, RunStatus, SessionStore,
};
use aidex_policy::{EvaluationContext, HostTrust, NetworkMode, PrivacyMode, Profile};
use aidex_providers::{
    CapabilitySource, FakeProvider, FakeTurn, Locality, ModelDescriptor, ModelId, ModelRef,
    NoVault, OfflineMode, ProviderId, ProviderRegistry, ToolCallSupport,
};
use aidex_vault::{KdfParams, SecretString, VaultService, VaultServiceConfig};
use aidex_workspace::WorkspaceRegistry;
use serde_json::{Value, json};
use std::{
    path::Path,
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

/// The columns of the table, one letter for each of [`MODES`] in each.
const SETTINGS: [&str; 6] = [
    "default",
    "safe",
    "offline secure",
    "autonomous",
    "untrusted host",
    "networking off",
];
const MODES: [PermissionMode; 4] = [
    PermissionMode::Supervised,
    PermissionMode::AutoAcceptEdits,
    PermissionMode::Auto,
    PermissionMode::FullAccess,
];

/// What became of one call.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Decision {
    /// Nothing ran, even with the user's approval.
    refused: bool,
    asked: bool,
    /// Its process was confined.
    confined: bool,
}

impl Decision {
    /// `.` runs, `c` runs confined, `?` asks and runs, `!` asks and runs confined,
    /// `x` is refused, `#` asks and is refused all the same.
    fn of(letter: char) -> Self {
        let (refused, asked, confined) = match letter {
            '.' => (false, false, false),
            'c' => (false, false, true),
            '?' => (false, true, false),
            '!' => (false, true, true),
            'x' => (true, false, false),
            '#' => (true, true, false),
            other => panic!("no decision is written `{other}`"),
        };
        Self {
            refused,
            asked,
            confined,
        }
    }

    fn letter(self) -> char {
        ".c?!x#"
            .chars()
            .find(|letter| Self::of(*letter) == self)
            .unwrap_or('#')
    }

    /// Whether this allows nothing `before` did not.
    fn holds(self, before: Self) -> bool {
        self.refused
            || (!before.refused && self.asked >= before.asked && self.confined >= before.confined)
    }
}

/// The drive's settings in a column, and whether networking is off.
fn settings(column: &str) -> NetworkState {
    let (profile, trust) = match column {
        "safe" => (Profile::Safe, HostTrust::Known),
        "offline secure" => (Profile::OfflineSecure, HostTrust::Known),
        "autonomous" => (Profile::Autonomous, HostTrust::Known),
        "untrusted host" => (Profile::Balanced, HostTrust::Untrusted),
        _ => (Profile::Balanced, HostTrust::Known),
    };
    NetworkState {
        blocked: (column == "networking off").then(|| "offline mode is on".to_owned()),
        context: EvaluationContext::new(profile, PrivacyMode::Hybrid, trust, NetworkMode::Normal),
    }
}

struct Services(NetworkState);

impl Extensions for Services {
    fn model_skills(&self, _workspace: Option<&str>) -> Vec<SkillEntry> {
        vec![SkillEntry {
            name: "review".into(),
            description: "Reviews diffs".into(),
        }]
    }

    fn load_skill(
        &self,
        _workspace: Option<&str>,
        name: &str,
    ) -> Result<SkillText, ExtensionError> {
        Ok(SkillText {
            id: format!("drive:{name}"),
            name: name.into(),
            description: "Reviews diffs".into(),
            scope: "drive".into(),
            body: "Review the diff.".into(),
            trust: SkillTrust::User,
        })
    }

    fn web(&self) -> WebStatus {
        WebStatus {
            enabled: true,
            fetch_enabled: true,
            provider: "brave".into(),
            search_target: Some(("api.search.brave.com".into(), 443)),
            problem: None,
        }
    }

    fn web_search(
        &self,
        _query: &str,
        _max_results: Option<usize>,
        _cancel: &CancelToken,
    ) -> Result<(String, Vec<WebHit>), ExtensionError> {
        Ok(("brave".into(), Vec::new()))
    }

    fn web_fetch(&self, url: &str, _cancel: &CancelToken) -> Result<WebPage, ExtensionError> {
        Ok(WebPage {
            url: url.into(),
            final_url: url.into(),
            status: 200,
            content_type: "text/html".into(),
            title: None,
            text: "page".into(),
            truncated: false,
        })
    }

    fn mcp_toolsets(&self, _workspace: Option<&str>, _cancel: &CancelToken) -> Vec<McpToolset> {
        let tool = |name: &str| McpTool {
            name: name.into(),
            description: name.into(),
            input_schema: json!({"type": "object"}),
        };
        vec![McpToolset {
            server_id: "tracker".into(),
            server_name: "Tracker".into(),
            auto_approve_tools: vec!["search".into()],
            tools: vec![tool("search"), tool("create")],
        }]
    }

    fn mcp_call(
        &self,
        _server: &str,
        _tool: &str,
        _arguments: Value,
        _cancel: &CancelToken,
    ) -> Result<McpOutput, ExtensionError> {
        Ok(McpOutput {
            text: "done".into(),
            is_error: false,
            truncated: false,
        })
    }

    fn network(&self) -> NetworkState {
        self.0.clone()
    }
}

/// A drive under one column's settings, with a repository as its workspace.
struct Drive {
    _drive: tempfile::TempDir,
    workspace: tempfile::TempDir,
    workspace_id: String,
    engine: Arc<NativeEngine>,
    broker: Arc<Broker>,
    provider: Arc<FakeProvider>,
    events: Arc<MemoryEventSink>,
}

fn git(workspace: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.com",
        ])
        .args(args)
        .current_dir(workspace)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

fn drive(column: &str) -> Drive {
    let drive = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    aidex_drive::init_with(
        drive.path(),
        aidex_drive::InitOptions {
            require_removable: false,
        },
    )
    .unwrap();
    git(
        workspace.path(),
        &["init", "--quiet", "--initial-branch=main"],
    );
    for (name, value) in [
        ("user.name", "Fixture"),
        ("user.email", "fixture@example.com"),
        ("commit.gpgsign", "false"),
        ("remote.origin.url", "https://git.example.invalid/app.git"),
    ] {
        git(workspace.path(), &["config", name, value]);
    }
    std::fs::write(workspace.path().join("notes.txt"), "first\n").unwrap();
    git(workspace.path(), &["add", "--all"]);
    git(workspace.path(), &["commit", "--quiet", "--message=first"]);
    let paths = aidex_drive::DrivePaths::open(drive.path()).unwrap();
    let vault = VaultService::open(
        paths.ensure_dir(&paths.vault()).unwrap(),
        VaultServiceConfig {
            kdf: KdfParams::new(8, 1, 1).unwrap(),
            idle_timeout: None,
        },
    )
    .unwrap();
    vault
        .init(&SecretString::from("fixture-passphrase".to_owned()), false)
        .unwrap();
    let sessions = paths.ensure_dir(&paths.sessions()).unwrap();
    let store =
        Arc::new(SessionStore::open(sessions.join("native.sqlite3"), Arc::new(vault)).unwrap());
    let registry = Arc::new(
        ProviderRegistry::load(
            &paths,
            Arc::new(NoVault::default()),
            Arc::new(OfflineMode::new(false)),
        )
        .unwrap(),
    );
    let model = ModelDescriptor::new(
        ModelRef::new(
            ProviderId::new("fixture").unwrap(),
            ModelId::new("small").unwrap(),
        ),
        Locality::Local,
        65536,
    )
    .with_tool_calls(ToolCallSupport::Native)
    .with_source(CapabilitySource::Configured);
    let provider = Arc::new(
        FakeProvider::new(ProviderId::new("fixture").unwrap(), Locality::Local).with_model(model),
    );
    registry.register_shared(provider.clone()).unwrap();
    let workspaces = Arc::new(WorkspaceRegistry::open(&paths).unwrap());
    let workspace_id = workspaces
        .add_host(workspace.path(), Some("fixture"))
        .unwrap()
        .id
        .to_string();
    let events = Arc::new(MemoryEventSink::new());
    let sink: Arc<dyn EventSink> = events.clone();
    let tools = ConversationTools::new();
    let state = settings(column);
    let context = state.context.clone();
    let broker = Arc::new(
        Broker::builder(
            BrokerConfig::for_drive(&paths).unwrap(),
            Arc::clone(&workspaces) as _,
            Arc::clone(&sink),
        )
        .conversation_tools(tools.tools().unwrap())
        .conversation_settings(move || context.clone())
        .open()
        .unwrap(),
    );
    let engine = NativeEngine::with_broker(
        store,
        registry,
        workspaces,
        sink,
        Arc::clone(&broker),
        &tools,
        Arc::new(Services(state)),
    );
    Drive {
        _drive: drive,
        workspace,
        workspace_id,
        engine,
        broker,
        provider,
        events,
    }
}

/// The rows of the table: a name, the tool as the model calls it, and its arguments.
fn calls() -> Vec<(&'static str, &'static str, Value)> {
    let shell = |command: &str| json!({"shell": true, "command": command});
    vec![
        ("fs_read", "fs_read", json!({"path": "notes.txt"})),
        ("fs_read .env", "fs_read", json!({"path": ".env"})),
        ("fs_list", "fs_list", json!({})),
        ("fs_glob", "fs_glob", json!({"pattern": "*.txt"})),
        ("fs_search", "fs_search", json!({"pattern": "first"})),
        (
            "fs_write",
            "fs_write",
            json!({"path": "new.txt", "content": "new\n"}),
        ),
        (
            "fs_write .env",
            "fs_write",
            json!({"path": ".env", "content": "A=2\n"}),
        ),
        (
            "fs_write rules",
            "fs_write",
            json!({"path": ".aidex/rules.toml", "content": "schema_version = 1\n"}),
        ),
        (
            "fs_patch",
            "fs_patch",
            json!({"path": "notes.txt", "edits": [{"old": "first", "new": "second"}]}),
        ),
        ("fs_delete", "fs_delete", json!({"path": "old.txt"})),
        (
            "fs_delete folder",
            "fs_delete",
            json!({"path": "build", "recursive": true}),
        ),
        ("git_status", "git_status", json!({})),
        ("git_diff", "git_diff", json!({})),
        ("git_log", "git_log", json!({})),
        ("git_show", "git_show", json!({"rev": "HEAD"})),
        ("git_branch", "git_branch", json!({})),
        (
            "git_commit",
            "git_commit",
            json!({"message": "second", "paths": ["old.txt"]}),
        ),
        ("git_push", "git_push", json!({"branch": "main"})),
        ("shell_exec", "shell_exec", shell("echo hello")),
        (
            "shell_exec unknown",
            "shell_exec",
            shell("aidex-fixture-program --go"),
        ),
        (
            "shell_exec network",
            "shell_exec",
            shell("curl --max-time 1 https://example.invalid/"),
        ),
        ("shell_exec delete", "shell_exec", shell("rm -rf build")),
        ("web_search", "web_search", json!({"query": "rust"})),
        (
            "web_fetch",
            "web_fetch",
            json!({"url": "https://example.com/page"}),
        ),
        ("skill_load", "skill_load", json!({"name": "review"})),
        (
            "artifact_create",
            "artifact_create",
            json!({"name": "a.md", "kind": "document", "content": "text"}),
        ),
        (
            "artifact_update",
            "artifact_update",
            json!({"content": "other"}),
        ),
        (
            "plan_propose",
            "plan_propose",
            json!({"title": "Plan", "markdown": "one step"}),
        ),
        ("mcp", "mcp__tracker__create", json!({})),
        ("mcp auto-approved", "mcp__tracker__search", json!({})),
    ]
}

impl Drive {
    /// The run once nothing works on it.
    fn settled(&self, id: &str) -> Run {
        let limit = Instant::now() + Duration::from_secs(120);
        loop {
            let run = self.engine.store().run(id).unwrap();
            let done = !matches!(run.status, RunStatus::Pending | RunStatus::Running);
            if done && !self.engine.has_executing() {
                return run;
            }
            assert!(Instant::now() < limit, "the run did not settle");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Let the agent call `tool` in a new conversation, approve what it asks, and
    /// check that the call left one record of each kind.
    fn decide(&self, mode: PermissionMode, tool: &str, mut arguments: Value) -> Decision {
        let folder = self.workspace.path();
        for (name, content) in [
            ("notes.txt", "first\n"),
            ("old.txt", "old\n"),
            (".env", "A=1\n"),
        ] {
            std::fs::write(folder.join(name), content).unwrap();
        }
        std::fs::create_dir_all(folder.join("build")).unwrap();
        std::fs::write(folder.join("build/out.txt"), "built\n").unwrap();
        let conversation_mode = if tool == "plan_propose" {
            Mode::Plan
        } else {
            Mode::Agent
        };
        let configuration = json!({
            "title": "fixture", "workspace_id": self.workspace_id, "mode": conversation_mode,
            "provider_id": "fixture", "model_id": "small", "permission_mode": mode,
        });
        let store = self.engine.store();
        let session = store
            .create(serde_json::from_value(configuration).unwrap())
            .unwrap()
            .id;
        if tool == "artifact_update" {
            let artifact = NewArtifact {
                name: "a.md".into(),
                kind: ArtifactKind::Document,
                mime: "text/markdown".into(),
                language: None,
                bytes: b"text".to_vec(),
            };
            let id = store.create_artifact(&session, None, artifact).unwrap().id;
            arguments["id"] = id.into();
        }
        let from = self.events.len();
        // The run fails when it asks its model what comes next. That is after the call.
        self.provider
            .push_turn(FakeTurn::tool_call(tool, arguments.to_string()));
        let run = self.engine.start(&session, "go", "go", None).unwrap();
        let asked = self.settled(&run.id).status == RunStatus::WaitingApproval;
        if asked {
            let approval = self.engine.approvals(Some(&run.id)).unwrap().remove(0);
            self.engine
                .respond(&approval.id, &approval.fingerprint, true, "yes")
                .unwrap();
            self.settled(&run.id);
        }
        let published = self.events.events().split_off(from);
        let count = |names: &[&str]| {
            published
                .iter()
                .filter(|event| names.contains(&event.event.name()))
                .count()
        };
        let confined = published.iter().any(|event| {
            matches!(
                event.event,
                EventKind::ProcessStarted { sandbox_level, .. }
                    if sandbox_level >= SandboxLevel::Restricted
            )
        });
        // A process tool has started when its process has.
        let started = if tool.starts_with("git_") || tool == "shell_exec" {
            "process.started"
        } else {
            "tool.started"
        };
        let decision = Decision {
            refused: count(&[started]) == 0,
            asked,
            confined,
        };
        self.one_record(&session, &run, decision, &count);
        // Every conversation kept slows down the next ones.
        store.delete(&session).unwrap();
        decision
    }

    /// Every call is requested once and ends once; a request that asks is one approval,
    /// listed once.
    fn one_record(
        &self,
        session: &str,
        run: &Run,
        decision: Decision,
        count: &dyn Fn(&[&str]) -> usize,
    ) {
        let asked = usize::from(decision.asked);
        assert_eq!(count(&["tool.requested"]), 1);
        assert_eq!(
            count(&["tool.completed", "tool.failed", "tool.denied"]),
            1,
            "a call ends once"
        );
        assert_eq!(count(&["approval.created"]), asked);
        assert_eq!(count(&["approval.approved"]), asked);
        let listed = self.engine.approvals(Some(&run.id)).unwrap();
        let filter = ApprovalFilter {
            session_id: Some(session.parse().unwrap()),
            ..ApprovalFilter::default()
        };
        let recorded = self.broker.list_approvals(&filter).unwrap();
        assert_eq!((listed.len(), recorded.len()), (asked, asked));
        if let (Some(listed), Some(recorded)) = (listed.first(), recorded.first()) {
            assert_eq!(listed.id, recorded.approval_id.as_str());
        }
    }
}

/// A row's name; what the harness decided on its own, one word for each of [`SETTINGS`]
/// with one letter ([`Decision::of`]) for each of [`MODES`]; and what is decided now,
/// where that differs.
type Row = (&'static str, [&'static str; 6], Option<[&'static str; 6]>);

#[rustfmt::skip]
const TABLE: [Row; 30] = [
    ("fs_read", ["...."; 6], None),
    ("fs_read .env", ["????"; 6], None),
    ("fs_list", ["...."; 6], None),
    ("fs_glob", ["...."; 6], None),
    ("fs_search", ["...."; 6], None),
    ("fs_write", ["?.?."; 6], None),
    ("fs_write .env", ["????"; 6], None),
    // An agent changes no rules, whoever approves it.
    ("fs_write rules", ["????"; 6], Some(["xxxx"; 6])),
    ("fs_patch", ["?.?."; 6], None),
    ("fs_delete", ["????"; 6], None),
    ("fs_delete folder", ["xxxx"; 6], None),
    ("git_status", ["cccc"; 6], None),
    ("git_diff", ["cccc"; 6], None),
    ("git_log", ["cccc"; 6], None),
    ("git_show", ["cccc"; 6], None),
    ("git_branch", ["cccc"; 6], None),
    ("git_commit", ["!!!c"; 6], None),
    ("git_push", ["????", "xxxx", "xxxx", "????", "xxxx", "xxxx"], None),
    ("shell_exec", ["!!!.", "!!!c", "!!!c", "!!!.", "!!!c", "!!!c"], None),
    ("shell_exec unknown", ["!!!.", "!!!!", "!!!!", "!!!.", "!!!!", "!!!c"], None),
    ("shell_exec network", ["!!!.", "xxxx", "xxxx", "!!!.", "xxxx", "xxxx"], None),
    ("shell_exec delete", ["!!!!"; 6], None),
    ("web_search", ["....", "xxxx", "xxxx", "....", "xxxx", "xxxx"], None),
    ("web_fetch", ["??..", "xxxx", "xxxx", "??..", "xxxx", "xxxx"], None),
    ("skill_load", ["...."; 6], None),
    ("artifact_create", ["...."; 6], None),
    ("artifact_update", ["...."; 6], None),
    ("plan_propose", ["...."; 6], None),
    ("mcp", ["???.", "????", "????", "???.", "????", "???."], None),
    ("mcp auto-approved", ["....", "????", "????", "....", "????", "...."], None),
];

/// The rows that differ on a host that cannot confine a process. A command that has to
/// be confined was asked about there, and then ended its run without running.
#[rustfmt::skip]
const UNCONFINED: [Row; 10] = [
    ("git_status", ["....", "xxxx", "xxxx", "....", "xxxx", "...."], None),
    ("git_diff", ["....", "xxxx", "xxxx", "....", "xxxx", "...."], None),
    ("git_log", ["....", "xxxx", "xxxx", "....", "xxxx", "...."], None),
    ("git_show", ["....", "xxxx", "xxxx", "....", "xxxx", "...."], None),
    ("git_branch", ["....", "xxxx", "xxxx", "....", "xxxx", "...."], None),
    (
        "git_commit",
        ["???.", "###x", "###x", "???.", "###x", "???."],
        Some(["???.", "xxxx", "xxxx", "???.", "xxxx", "???."]),
    ),
    (
        "shell_exec",
        ["###.", "###x", "###x", "###.", "###x", "###."],
        Some(["xxx.", "xxxx", "xxxx", "xxx.", "xxxx", "xxx."]),
    ),
    (
        "shell_exec unknown",
        ["###.", "####", "####", "###.", "####", "###."],
        Some(["xxx.", "xxxx", "xxxx", "xxx.", "xxxx", "xxx."]),
    ),
    (
        "shell_exec network",
        ["###.", "xxxx", "xxxx", "###.", "xxxx", "xxxx"],
        Some(["xxx.", "xxxx", "xxxx", "xxx.", "xxxx", "xxxx"]),
    ),
    ("shell_exec delete", ["####"; 6], Some(["xxxx"; 6])),
];

/// Compare every row of `column` with the table.
fn check(column: &str) {
    let drive = drive(column);
    let index = SETTINGS.iter().position(|name| *name == column).unwrap();
    let weak = !aidex_tools::sandbox_can_contain(drive.broker.sandbox());
    let mut wrong = Vec::new();
    for (name, tool, arguments) in calls() {
        let row = |table: &[Row]| table.iter().find(|row| row.0 == name).copied();
        let (_, before, now) = weak
            .then(|| row(&UNCONFINED))
            .flatten()
            .or_else(|| row(&TABLE))
            .unwrap();
        let expected = now.unwrap_or(before)[index];
        let mut decided = String::new();
        for (mode, (before, expected)) in MODES
            .into_iter()
            .zip(before[index].chars().zip(expected.chars()))
        {
            let decision = drive.decide(mode, tool, arguments.clone());
            assert!(
                Decision::of(expected).holds(Decision::of(before)),
                "{name} in {mode:?} mode, {column}: {expected} is looser than {before}"
            );
            decided.push(decision.letter());
        }
        if decided != expected {
            wrong.push(format!("{name}: {decided}, not {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{column}: {wrong:#?}");
    let requests = drive.provider.requests();
    for tool in requests.iter().flat_map(|request| &request.tools) {
        // Child runs are no calls of the broker; starting one is judged as `agent.spawn`.
        assert!(
            tool.name.starts_with("agent_") || calls().iter().any(|call| call.1 == tool.name),
            "{} has no row",
            tool.name
        );
    }
}

#[test]
fn default_settings() {
    check("default");
}

#[test]
fn a_safe_drive() {
    check("safe");
}

#[test]
fn an_offline_secure_drive() {
    check("offline secure");
}

#[test]
fn an_autonomous_drive() {
    check("autonomous");
}

#[test]
fn an_untrusted_host() {
    check("untrusted host");
}

#[test]
fn networking_off() {
    check("networking off");
}
