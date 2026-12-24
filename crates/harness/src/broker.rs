//! Native ownership of execution permits and the tool registry.
use crate::{
    NativeEngine,
    extensions::Extensions,
    launcher::{NativeLauncher, ScratchSweep},
    telemetry::ToolEventSink,
};
use aidex_core::{EntityId, WorkspacePath};
use aidex_events::{Cursor, EventError, EventKind, EventScope, EventSink, NullEventSink};
use aidex_native_sessions::{PermissionMode, SessionDetail};
use aidex_policy::{
    EvaluationContext, HostTrust, NetworkMode, PolicySet, PrivacyMode, Profile, ProjectRules,
    evaluate,
};
use aidex_sandbox::{Sandbox, SandboxLevel};
use aidex_tools::{
    ExecutionPermit, PermitIssuer, PlanFingerprint, ToolContext, ToolError, ToolId, ToolOutput,
    ToolPlan, ToolRegistry, sandbox_can_contain,
};
use aidex_workspace::{WorkspaceHandle, WorkspaceRegistry};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
pub(crate) struct Broker {
    pub tools: ToolRegistry,
    pub sandbox: Sandbox,
    pub workspaces: Arc<WorkspaceRegistry>,
    scratch: PathBuf,
    /// The offline switch, emergency stop, and the drive's policy settings
    /// that every native action is evaluated under.
    extensions: Arc<dyn Extensions>,
}
/// Why a model's tool call could not be planned.
#[derive(Debug)]
pub(crate) enum PrepareError {
    /// The call is malformed in a way the model can correct (an unknown
    /// tool, invalid arguments, a missing file, a patch that does not
    /// apply). Nothing was started; the model receives the code and message.
    Repairable { code: String, message: String },
    /// Anything else (a policy denial, a path outside the workspace, an
    /// unavailable workspace) fails the run.
    Fatal(String),
}
impl std::fmt::Display for PrepareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Repairable { message, .. } | Self::Fatal(message) => f.write_str(message),
        }
    }
}
impl From<String> for PrepareError {
    fn from(message: String) -> Self {
        Self::Fatal(message)
    }
}
impl From<&str> for PrepareError {
    fn from(message: &str) -> Self {
        Self::Fatal(message.into())
    }
}
impl From<PrepareError> for String {
    fn from(error: PrepareError) -> Self {
        error.to_string()
    }
}
impl PrepareError {
    fn repairable(code: &str, message: &str) -> Self {
        Self::Repairable {
            code: code.into(),
            message: message.into(),
        }
    }
}
/// A planning failure of the tool itself. Errors about the call's own input
/// or the state of the workspace are repairable; paths outside the
/// workspace, forbidden or linked targets, and malformed paths are not.
fn planning_error(error: ToolError) -> PrepareError {
    let repairable = match &error {
        ToolError::InvalidInput { reason, .. } => *reason != aidex_tools::InputError::InvalidPath,
        ToolError::UnknownTool(_)
        | ToolError::NotFound { .. }
        | ToolError::WrongKind { .. }
        | ToolError::TooLarge { .. }
        | ToolError::Conflict { .. }
        | ToolError::PatchFailed { .. } => true,
        _ => false,
    };
    if repairable {
        PrepareError::Repairable {
            code: error.reason().into(),
            message: error.to_string(),
        }
    } else {
        PrepareError::Fatal(error.to_string())
    }
}
/// The policy profile a permission mode is evaluated under.
fn profile_for(mode: PermissionMode) -> Profile {
    if mode == PermissionMode::FullAccess {
        Profile::Autonomous
    } else {
        Profile::Balanced
    }
}
/// Adds the stored call id to the events the tool registry publishes, which
/// knows a call only by its event id.
struct StoredCall {
    events: Arc<dyn EventSink>,
    id: String,
}
impl EventSink for StoredCall {
    fn emit(&self, scope: EventScope, mut event: EventKind) -> Result<Cursor, EventError> {
        if let EventKind::ToolStarted { stored_call_id, .. }
        | EventKind::ToolCompleted { stored_call_id, .. }
        | EventKind::ToolFailed { stored_call_id, .. } = &mut event
        {
            *stored_call_id = Some(self.id.clone());
        }
        self.events.emit(scope, event)
    }
}
pub(crate) struct Prepared {
    pub context: ToolContext,
    pub plan: ToolPlan,
    /// The call's id in the stored messages, which its events carry too.
    pub stored_call_id: String,
    pub needs_approval: bool,
    pub before: Vec<(String, Option<String>)>,
    policy_fingerprint: String,
    /// The conversation's permission mode and the context it gave with the
    /// drive's settings when the plan was evaluated.
    mode: PermissionMode,
    evaluation: EvaluationContext,
    /// The plan reaches the network, so it also obeys the offline switch.
    networked: bool,
    /// The isolation the plan's processes run at.
    level: SandboxLevel,
}
impl NativeEngine {
    /// Start removing the process scratch folders an earlier run left behind
    /// (it was killed, or the drive was pulled). Call only once this process is
    /// the drive's only daemon and no tool is running. What is listed now is
    /// removed in the background, until the result is dropped.
    pub fn sweep_scratch(&self) -> ScratchSweep {
        self.broker.sweep_scratch()
    }
}
impl Broker {
    fn sweep_scratch(&self) -> ScratchSweep {
        let mut leftovers = Vec::new();
        // Tool calls, and the desktop's read-only workspace inspection.
        let inspection = self
            .workspaces
            .paths()
            .sessions()
            .join("inspection-processes");
        for root in [&self.scratch, &inspection] {
            // A link in place of the folder itself is not ours to follow.
            if !std::fs::symlink_metadata(root).is_ok_and(|metadata| metadata.is_dir()) {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(root) else {
                continue;
            };
            leftovers.extend(entries.flatten().map(|entry| entry.path()));
        }
        ScratchSweep::start(leftovers)
    }
    pub(crate) fn policy_state(
        &self,
        root: Option<&Path>,
        workspace: Option<&EntityId>,
    ) -> Result<(PolicySet, String), String> {
        let dir = self.workspaces.paths().policies();
        let mut policies = PolicySet::load(&dir).map_err(|e| e.to_string())?;
        let mut files = std::fs::read_dir(&dir)
            .map_err(|e| e.to_string())?
            .map(|e| e.map(|e| e.path()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        files.retain(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("toml"))
        });
        files.sort();
        let mut data = Vec::new();
        for file in files {
            data.extend(
                file.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .as_bytes(),
            );
            data.extend(std::fs::read(file).map_err(|e| e.to_string())?);
        }
        if let (Some(root), Some(workspace)) = (root, workspace) {
            let project = root.join(aidex_policy::PROJECT_RULES_FILE);
            if project.exists() {
                policies.set_project_rules(
                    workspace.clone(),
                    ProjectRules::load(&project).map_err(|e| e.to_string())?,
                );
                data.extend(std::fs::read(project).map_err(|e| e.to_string())?);
            }
        }
        Ok((policies, aidex_native_sessions::digest(&data)))
    }
    pub fn authorize_native(
        &self,
        session: &str,
        config: &aidex_native_sessions::SessionConfig,
        action: aidex_policy::Action,
        locality: Option<aidex_policy::ModelLocality>,
    ) -> Result<(), String> {
        let workspace = config
            .workspace_id
            .as_ref()
            .map(EntityId::new)
            .transpose()
            .map_err(|e| e.to_string())?;
        let root = workspace
            .as_ref()
            .map(|id| self.workspaces.handle(id).map(|h| h.root().display_root()))
            .transpose()
            .map_err(|e| e.to_string())?;
        let (policies, _) = self.policy_state(root.as_deref(), workspace.as_ref())?;
        // A native provider's client passes the egress gate, which evaluates
        // the drive's settings against the host it dials. That host is not
        // known here, so judging it again would refuse what the gate allows.
        // External runtimes dial for themselves and are judged here.
        let context = if action == aidex_policy::Action::ModelInvoke && config.runtime_id.is_none()
        {
            EvaluationContext::new(
                profile_for(config.permission_mode),
                PrivacyMode::Hybrid,
                HostTrust::Trusted,
                NetworkMode::Unrestricted,
            )
        } else {
            let mut context = self.drive_context(config.permission_mode);
            // No destination is named here, and the normal network mode
            // asks about every unnamed one. The stricter modes still refuse.
            if context.effective_network_mode() == NetworkMode::Normal {
                context.network_mode = NetworkMode::Unrestricted;
            }
            context
        };
        let mut intent = aidex_policy::Intent::new(
            action,
            EntityId::new(session).map_err(|e| e.to_string())?,
            "native execution action",
        );
        intent.workspace_id = workspace;
        intent.attributes.model_locality = locality;
        let decision = evaluate(&policies, &context, &intent);
        if decision.verdict.is_deny() {
            return Err(format!("policy denied: {}", decision.reason));
        }
        if decision.verdict.requires_approval() || decision.rate_limit.is_some() {
            return Err(format!(
                "this action needs an approval that cannot be asked for here: {}",
                decision.reason
            ));
        }
        Ok(())
    }
    pub fn new(
        workspaces: Arc<WorkspaceRegistry>,
        scratch: PathBuf,
        extensions: Arc<dyn Extensions>,
    ) -> Self {
        Self {
            tools: ToolRegistry::with_builtin_tools(),
            sandbox: Sandbox::locate(),
            workspaces,
            scratch,
            extensions,
        }
    }
    /// A process launcher for one plan, publishing its `process.*` events to
    /// `events`.
    fn launcher(
        &self,
        fingerprint: PlanFingerprint,
        level: SandboxLevel,
        events: Arc<dyn EventSink>,
        scope: EventScope,
    ) -> Arc<NativeLauncher> {
        Arc::new(NativeLauncher::new(
            self.sandbox.clone(),
            self.scratch.clone(),
            fingerprint,
            level,
            events,
            scope,
        ))
    }
    /// Plan a model's tool call under the session's permission mode and the
    /// drive and project policies. The plan's context publishes no events;
    /// [`execute_observed`](Self::execute_observed) attaches a sink when it
    /// runs.
    pub fn prepare(
        &self,
        s: &SessionDetail,
        call: &aidex_providers::ToolCall,
    ) -> Result<Prepared, PrepareError> {
        let workspace = s
            .configuration
            .workspace_id
            .as_ref()
            .ok_or("agent tools require a selected workspace")?;
        let handle = self
            .workspaces
            .handle(&EntityId::new(workspace).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let context = ToolContext::new(
            EntityId::new(&s.id).map_err(|e| e.to_string())?,
            handle.id().clone(),
            EntityId::generate("call").map_err(|e| e.to_string())?,
            Arc::new(handle.root().clone()),
            Arc::new(NullEventSink),
        );
        let tool = self.tools.resolve_model_name(&call.name).ok_or_else(|| {
            PrepareError::repairable(
                "unknown_tool",
                "unknown native tool; call one of the offered tools",
            )
        })?;
        let input: serde_json::Value = serde_json::from_str(&call.arguments).map_err(|_| {
            PrepareError::repairable("invalid_input", "tool arguments are not valid JSON")
        })?;
        // A repairable error is first checked against policy for the path it
        // is about ([`Self::guard_repairable`]): its text may tell what is
        // (or is not) in a file the model may not read.
        let guard = |error: PrepareError| self.guard_repairable(s, &handle, tool, &input, error);
        if tool.as_str() == "fs.delete" {
            if input
                .get("recursive")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                return Err("native deletion never removes directories recursively".into());
            }
            let path = input.get("path").and_then(|v| v.as_str()).ok_or_else(|| {
                PrepareError::repairable("invalid_input", "delete path is required")
            })?;
            let absolute = handle
                .resolve(
                    &WorkspacePath::new(path).map_err(|e| e.to_string())?,
                    aidex_workspace::Access::Create,
                )
                .map_err(|e| e.to_string())?;
            match std::fs::symlink_metadata(&absolute) {
                Ok(metadata) if metadata.is_file() => {}
                Ok(metadata) if metadata.is_dir() => {
                    return Err(guard(PrepareError::repairable(
                        "wrong_kind",
                        "native deletion requires a regular file; directories are refused",
                    )));
                }
                Ok(_) => {
                    return Err(
                        "native deletion requires a regular file; links and special files are \
                         refused"
                            .into(),
                    );
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Err(guard(PrepareError::Repairable {
                        code: "not_found".into(),
                        message: format!("`{path}` does not exist"),
                    }));
                }
                Err(error) => return Err(error.to_string().into()),
            }
        }
        let plan = self
            .tools
            .plan(&context, tool, input.clone())
            .map_err(|error| guard(planning_error(error)))?;
        let (policies, policy_fingerprint) =
            self.policy_state(Some(&handle.root().display_root()), Some(handle.id()))?;
        // A plan that reaches the network (a push, a networked command) is
        // also refused while offline or stopped.
        let mode = s.configuration.permission_mode;
        let networked = plan.facts().network.is_some();
        let evaluation = if networked {
            self.network_context(mode)?
        } else {
            self.drive_context(mode)
        };
        let mut needs_approval = tool.as_str() == "fs.delete";
        let mut level = SandboxLevel::Brokered;
        for intent in plan.intents() {
            let d = evaluate(&policies, &evaluation, &intent);
            if d.verdict.is_deny() {
                return Err(PrepareError::Fatal(format!("policy denied: {}", d.reason)));
            }
            if d.rate_limit.is_some() {
                return Err("rate-limited tools unavailable in native v1".into());
            }
            needs_approval |= d.verdict.requires_approval();
            let candidate = match d.sandbox {
                aidex_policy::SandboxLevel::Direct | aidex_policy::SandboxLevel::Brokered => {
                    SandboxLevel::Brokered
                }
                aidex_policy::SandboxLevel::Restricted => SandboxLevel::Restricted,
                aidex_policy::SandboxLevel::Ephemeral => SandboxLevel::Ephemeral,
            };
            level = level.max(candidate);
        }
        let read_only = self
            .tools
            .descriptor(tool)
            .ok_or("unknown native tool")?
            .risk
            .is_read_only();
        let edits = matches!(tool.as_str(), "fs.write" | "fs.patch");
        needs_approval |= match s.configuration.permission_mode {
            PermissionMode::Supervised | PermissionMode::Auto => !read_only,
            PermissionMode::AutoAcceptEdits => !read_only && !edits,
            PermissionMode::FullAccess => false,
        };
        // Full access explicitly opts into brokered, same-user shell. Other modes
        // request filesystem confinement and fail closed on unsupported hosts.
        if tool.as_str() == "shell.exec"
            && s.configuration.permission_mode != PermissionMode::FullAccess
        {
            level = level.max(SandboxLevel::Restricted);
        }
        if plan.facts().command.is_some() && self.must_cut_network(mode) {
            level = level.max(SandboxLevel::Restricted);
        }
        let launcher = self.launcher(
            plan.fingerprint(),
            level,
            Arc::new(NullEventSink),
            context.scope(),
        );
        let context = context.with_launcher(launcher);
        let mut before = vec![];
        for p in &plan.facts().paths {
            if p.access.is_write() {
                let path = WorkspacePath::new(&p.path).map_err(|e| e.to_string())?;
                let absolute = handle
                    .resolve(&path, aidex_workspace::Access::Create)
                    .map_err(|e| e.to_string())?;
                let prior = if absolute.exists() {
                    let bytes = std::fs::read(&absolute).map_err(|e| e.to_string())?;
                    if bytes.len() > 4 * 1024 * 1024 {
                        return Err("checkpoint file exceeds size bound".into());
                    }
                    Some(
                        String::from_utf8(bytes)
                            .map_err(|_| "checkpoint supports UTF-8 files only")?,
                    )
                } else {
                    None
                };
                before.push((p.path.clone(), prior));
            }
        }
        Ok(Prepared {
            context,
            plan,
            stored_call_id: call.id.clone(),
            needs_approval,
            before,
            policy_fingerprint,
            mode,
            evaluation,
            networked,
            level,
        })
    }
    /// `error`, unless it is repairable and about a path the model may not
    /// read. A planning error's text (a patch that does not apply, how often
    /// a string occurs, a missing file, the wrong kind of entry) tells what
    /// is, or is not, in the file, so it reaches the model only when policy
    /// lets the session read the call's `path` without an approval and does
    /// not deny the tool's own action there. Otherwise the call fails the
    /// run: with the policy's denial, or with a fixed text when reading needs
    /// an approval or is rate limited. Errors of calls without a `path`
    /// argument are kept.
    fn guard_repairable(
        &self,
        s: &SessionDetail,
        handle: &WorkspaceHandle,
        tool: &ToolId,
        input: &serde_json::Value,
        error: PrepareError,
    ) -> PrepareError {
        if !matches!(error, PrepareError::Repairable { .. }) {
            return error;
        }
        let Some(path) = input.get("path").and_then(serde_json::Value::as_str) else {
            return error;
        };
        match self.readable_path(s, handle, tool, path) {
            Ok(()) => error,
            Err(refusal) => PrepareError::Fatal(refusal),
        }
    }
    /// Whether policy lets the session read `path` without an approval, and
    /// does not deny `tool`'s own action there.
    fn readable_path(
        &self,
        s: &SessionDetail,
        handle: &WorkspaceHandle,
        tool: &ToolId,
        path: &str,
    ) -> Result<(), String> {
        const PROTECTED: &str = "the call could not be planned for a protected path";
        let scopes = aidex_tools::path_scopes(handle.root(), path).map_err(|_| PROTECTED)?;
        let action = self
            .tools
            .descriptor(tool)
            .map(|descriptor| descriptor.risk.action)
            .ok_or(PROTECTED)?;
        let (policies, _) =
            self.policy_state(Some(&handle.root().display_root()), Some(handle.id()))?;
        let context = self.drive_context(s.configuration.permission_mode);
        let session = EntityId::new(&s.id).map_err(|e| e.to_string())?;
        let decide = |action| {
            let mut intent =
                aidex_policy::Intent::new(action, session.clone(), "check a planning error")
                    .with_workspace(handle.id().clone())
                    .with_tool(tool.entity_id().clone());
            intent.attributes.paths = scopes.clone();
            evaluate(&policies, &context, &intent)
        };
        let read = decide(aidex_policy::Action::FsRead);
        let own = decide(action);
        for decision in [&read, &own] {
            if decision.verdict.is_deny() {
                return Err(format!("policy denied: {}", decision.reason));
            }
        }
        if read.verdict.requires_approval() || read.rate_limit.is_some() {
            return Err(PROTECTED.into());
        }
        Ok(())
    }
    /// The context a conversation's actions are evaluated under: the drive's
    /// privacy, host-trust, and network-mode settings, with the stricter of
    /// the drive's profile and the one the permission mode asks for. Balanced
    /// is every drive's default, so only the safe and offline-secure profiles
    /// hold back a conversation given full access.
    fn drive_context(&self, mode: PermissionMode) -> EvaluationContext {
        let mut context = self.extensions.network().context;
        let asked = profile_for(mode);
        context.profile = if asked == Profile::Autonomous && context.profile == Profile::Balanced {
            asked
        } else {
            Profile::stricter(asked, context.profile)
        };
        context
    }
    /// [`drive_context`](Self::drive_context) for a plan that reaches the
    /// network: refused while the offline switch or an emergency stop is on.
    fn network_context(&self, mode: PermissionMode) -> Result<EvaluationContext, String> {
        if let Some(reason) = self.extensions.network().blocked {
            return Err(format!(
                "policy denied: network access is unavailable ({reason})"
            ));
        }
        Ok(self.drive_context(mode))
    }
    /// Classification misses programs that use the network, so with networking
    /// off every command runs where the sandbox denies it, if this host has one.
    fn must_cut_network(&self, mode: PermissionMode) -> bool {
        self.network_context(mode).map_or(true, |context| {
            context.effective_network_mode() == NetworkMode::Offline
        }) && sandbox_can_contain(&self.sandbox)
    }
    /// Run a prepared plan without publishing events (checkpoint restores,
    /// automatic prompt context).
    pub fn execute(&self, p: &Prepared, issuer: PermitIssuer) -> Result<ToolOutput, String> {
        self.execute_in(p, &p.context, issuer)
    }
    /// Run a prepared plan, publishing its `tool.*`, `file.changed`,
    /// `diff.created`, and `process.*` events to `events` as metadata only
    /// ([`ToolEventSink`]).
    pub fn execute_observed(
        &self,
        p: &Prepared,
        issuer: PermitIssuer,
        events: Arc<dyn EventSink>,
    ) -> Result<ToolOutput, String> {
        let events: Arc<dyn EventSink> = Arc::new(ToolEventSink::new(Arc::new(StoredCall {
            events,
            id: p.stored_call_id.clone(),
        })));
        let mut context = p.context.clone();
        context.events = Arc::clone(&events);
        let scope = context.scope();
        let context =
            context.with_launcher(self.launcher(p.plan.fingerprint(), p.level, events, scope));
        self.execute_in(p, &context, issuer)
    }
    fn execute_in(
        &self,
        p: &Prepared,
        context: &ToolContext,
        issuer: PermitIssuer,
    ) -> Result<ToolOutput, String> {
        let (_, current) = self.policy_state(
            Some(&p.context.root.display_root()),
            Some(&p.context.workspace_id),
        )?;
        if current != p.policy_fingerprint {
            return Err("policy changed since tool planning; request a new plan".into());
        }
        // The offline switch, an emergency stop, or the drive's settings may
        // have changed while the plan waited for approval.
        let current = if p.networked {
            self.network_context(p.mode)?
        } else {
            self.drive_context(p.mode)
        };
        // The offline switch leaves those settings as they are, and a command
        // planned with a network must not keep it.
        let keeps_network = p.plan.facts().command.is_some() && p.level < SandboxLevel::Restricted;
        if current != p.evaluation || (keeps_network && self.must_cut_network(p.mode)) {
            return Err("policy changed since tool planning; request a new plan".into());
        }
        self.tools
            .execute(context, &p.plan, ExecutionPermit::for_plan(&p.plan, issuer))
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NetworkState, NoExtensions};
    use serde_json::{Value, json};
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    };

    struct Drive {
        context: Mutex<EvaluationContext>,
        offline: AtomicBool,
    }
    impl Extensions for Drive {
        fn network(&self) -> NetworkState {
            NetworkState {
                blocked: self
                    .offline
                    .load(Ordering::SeqCst)
                    .then(|| "offline mode is on".to_owned()),
                context: self.context.lock().unwrap().clone(),
            }
        }
    }

    struct Fixture {
        _drive: tempfile::TempDir,
        _workspace: tempfile::TempDir,
        drive: Arc<Drive>,
        broker: Broker,
        workspace: String,
    }

    fn fixture() -> Fixture {
        let drive_dir = tempfile::tempdir().unwrap();
        let workspace = tempfile::tempdir().unwrap();
        aidex_drive::init_with(
            drive_dir.path(),
            aidex_drive::InitOptions {
                require_removable: false,
            },
        )
        .unwrap();
        let paths = aidex_drive::DrivePaths::open(drive_dir.path()).unwrap();
        let workspaces = Arc::new(WorkspaceRegistry::open(&paths).unwrap());
        let added = workspaces
            .add_host(workspace.path(), Some("fixture"))
            .unwrap();
        let drive = Arc::new(Drive {
            context: Mutex::new(NoExtensions.network().context),
            offline: AtomicBool::new(false),
        });
        Fixture {
            broker: Broker::new(workspaces, drive_dir.path().join("scratch"), drive.clone()),
            workspace: added.id.as_str().to_owned(),
            _drive: drive_dir,
            _workspace: workspace,
            drive,
        }
    }

    impl Fixture {
        fn set(&self, profile: Profile, host_trust: HostTrust) {
            let mut context = self.drive.context.lock().unwrap();
            context.profile = profile;
            context.host_trust = host_trust;
        }

        fn session(&self, mode: PermissionMode) -> SessionDetail {
            let mut session: SessionDetail = serde_json::from_value(json!({
                "id": "ses_fixture",
                "workspace_id": self.workspace,
                "provider_id": "fixture",
                "model_id": "small",
                "pinned": false,
                "created_at": 0,
                "messages": [],
                "runs": [],
                "approvals": [],
                "checkpoints": [],
            }))
            .unwrap();
            session.configuration.permission_mode = mode;
            session
        }

        fn prepare(&self, mode: PermissionMode, tool: &str, arguments: Value) -> Prepared {
            let call = aidex_providers::ToolCall {
                id: "call_model".into(),
                name: tool.into(),
                arguments: arguments.to_string(),
                provider_metadata: None,
            };
            self.broker.prepare(&self.session(mode), &call).unwrap()
        }

        fn decision(&self, mode: PermissionMode, tool: &str, arguments: Value) -> (bool, bool) {
            let prepared = self.prepare(mode, tool, arguments);
            (
                prepared.needs_approval,
                prepared.level >= SandboxLevel::Restricted,
            )
        }
    }

    fn write() -> Value {
        json!({"path": "file.txt", "content": "new"})
    }

    /// A command the balanced profile runs confined and the safe one asks about.
    fn shell() -> Value {
        json!({"shell": true, "command": "mkdir build"})
    }

    const TIGHTENED: [(Profile, HostTrust); 2] = [
        (Profile::Safe, HostTrust::Known),
        (Profile::Balanced, HostTrust::Untrusted),
    ];

    #[test]
    fn the_safe_profile_and_an_untrusted_host_raise_the_level_of_file_writes() {
        let f = fixture();
        f.set(Profile::Autonomous, HostTrust::Known);
        for mode in [PermissionMode::FullAccess, PermissionMode::AutoAcceptEdits] {
            assert_eq!(f.decision(mode, "fs_write", write()), (false, false));
        }
        for (profile, trust) in TIGHTENED {
            f.set(profile, trust);
            for mode in [PermissionMode::FullAccess, PermissionMode::AutoAcceptEdits] {
                assert_eq!(f.decision(mode, "fs_write", write()), (false, true));
            }
        }
    }

    #[test]
    fn the_safe_profile_and_an_untrusted_host_ask_before_shell_commands() {
        let f = fixture();
        f.set(Profile::Autonomous, HostTrust::Known);
        assert_eq!(
            f.decision(PermissionMode::FullAccess, "shell_exec", shell()),
            (false, false)
        );
        for (profile, trust) in TIGHTENED {
            f.set(profile, trust);
            assert_eq!(
                f.decision(PermissionMode::FullAccess, "shell_exec", shell()),
                (true, true)
            );
        }
    }

    #[test]
    fn a_conversation_mode_cannot_loosen_the_drive_profile_or_the_reverse() {
        let f = fixture();
        // The drive's safe profile holds back what full access alone would not.
        f.set(Profile::Safe, HostTrust::Known);
        assert_eq!(
            f.decision(PermissionMode::FullAccess, "shell_exec", shell()),
            (true, true)
        );
        // An autonomous drive does not remove a supervised conversation's approvals.
        f.set(Profile::Autonomous, HostTrust::Known);
        assert!(
            f.decision(PermissionMode::Supervised, "shell_exec", shell())
                .0
        );
    }

    #[test]
    fn full_access_on_a_default_drive_needs_no_confinement_from_the_host() {
        let mut f = fixture();
        // As on a host that cannot confine processes.
        f.broker.sandbox = Sandbox::new(f._drive.path().join("no-such-helper"));
        assert_eq!(
            f.drive.context.lock().unwrap().profile,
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
                f.decision(PermissionMode::FullAccess, "shell_exec", command.clone()),
                (false, false),
                "{command}"
            );
        }
        // The other modes still ask for confinement and so fail there.
        assert!(
            f.decision(PermissionMode::Supervised, "shell_exec", shell())
                .1
        );
        // A tighter drive or a host that is not trusted holds full access back.
        for (profile, trust) in [
            (Profile::Safe, HostTrust::Known),
            (Profile::OfflineSecure, HostTrust::Known),
            (Profile::Balanced, HostTrust::Restricted),
            (Profile::Balanced, HostTrust::Untrusted),
        ] {
            f.set(profile, trust);
            assert!(
                f.decision(PermissionMode::FullAccess, "shell_exec", shell())
                    .1,
                "{profile:?} {trust:?}"
            );
        }
    }

    #[test]
    fn a_plan_is_refused_once_the_drive_settings_tighten() {
        let f = fixture();
        let prepared = f.prepare(PermissionMode::Supervised, "fs_write", write());
        f.set(Profile::Safe, HostTrust::Known);
        let refused = f
            .broker
            .execute(&prepared, PermitIssuer::ReadOnly)
            .unwrap_err();
        assert!(refused.contains("policy changed"), "{refused}");
    }

    #[test]
    fn external_runtimes_and_child_agents_follow_the_drive_settings() {
        let f = fixture();
        let native = f.session(PermissionMode::FullAccess).configuration;
        let mut external = native.clone();
        external.runtime_id = Some("omp".into());
        let invoke = |config: &aidex_native_sessions::SessionConfig| {
            f.broker.authorize_native(
                "ses_fixture",
                config,
                aidex_policy::Action::ModelInvoke,
                Some(aidex_policy::ModelLocality::Remote),
            )
        };
        let spawn = || {
            f.broker.authorize_native(
                "ses_fixture",
                &native,
                aidex_policy::Action::AgentSpawn,
                None,
            )
        };
        assert_eq!(invoke(&external), Ok(()));
        assert_eq!(spawn(), Ok(()));
        for (profile, trust) in TIGHTENED {
            f.set(profile, trust);
            assert!(invoke(&external).is_err(), "{profile} {trust}");
            assert!(spawn().is_err(), "{profile} {trust}");
            // The egress gate judges a native provider with its host.
            assert_eq!(invoke(&native), Ok(()));
        }
        f.set(Profile::Balanced, HostTrust::New);
        let refused = invoke(&external).unwrap_err();
        assert!(refused.contains("needs an approval"), "{refused}");
        f.set(Profile::Balanced, HostTrust::Known);
        f.drive.context.lock().unwrap().privacy = PrivacyMode::LocalOnly;
        assert!(invoke(&external).unwrap_err().contains("policy denied"));
    }

    #[cfg(unix)]
    const MODES: [PermissionMode; 4] = [
        PermissionMode::Supervised,
        PermissionMode::AutoAcceptEdits,
        PermissionMode::Auto,
        PermissionMode::FullAccess,
    ];

    /// Each way the drive can have networking off.
    #[cfg(unix)]
    const NETWORKING_OFF: [&str; 4] = [
        "offline switch",
        "offline mode",
        "air-gapped",
        "offline-secure profile",
    ];

    #[cfg(unix)]
    impl Fixture {
        fn turn_networking_off(&self, how: &str) {
            let mut context = self.drive.context.lock().unwrap();
            match how {
                "offline switch" => self.drive.offline.store(true, Ordering::SeqCst),
                "offline mode" => context.network_mode = NetworkMode::Offline,
                "air-gapped" => context.privacy = PrivacyMode::AirGapped,
                _ => context.profile = Profile::OfflineSecure,
            }
        }

        /// Networking on, with a new drive's settings.
        fn turn_networking_on(&self) {
            self.drive.offline.store(false, Ordering::SeqCst);
            *self.drive.context.lock().unwrap() = NoExtensions.network().context;
        }

        /// A script in the workspace that connects to the returned listener,
        /// and the call that runs it. Nothing in the call says it connects.
        fn connecting_call(&self) -> (std::net::TcpListener, Value) {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let port = listener.local_addr().unwrap().port();
            std::fs::write(
                self._workspace.path().join("x.py"),
                format!("import socket; socket.create_connection(('127.0.0.1', {port}), 5)\n"),
            )
            .unwrap();
            (listener, json!({"program": "python3", "args": ["x.py"]}))
        }
    }

    /// Whether this host's sandbox can take the network from a command.
    #[cfg(unix)]
    fn can_contain() -> bool {
        let contained = sandbox_can_contain(&Sandbox::locate());
        if !contained {
            eprintln!("note: `restricted` is unavailable here; skipping");
        }
        contained
    }

    #[cfg(unix)]
    #[test]
    fn commands_have_no_network_in_any_mode_while_networking_is_off() {
        if !can_contain() {
            return;
        }
        let f = fixture();
        let (listener, call) = f.connecting_call();
        let connects = |mode| {
            let prepared = f.prepare(mode, "shell_exec", call.clone());
            f.broker
                .execute(&prepared, PermitIssuer::Development)
                .unwrap();
            listener.accept().is_ok()
        };
        for mode in MODES {
            f.turn_networking_on();
            // Only full access leaves a command its network.
            assert_eq!(
                connects(mode),
                mode == PermissionMode::FullAccess,
                "{mode:?}"
            );
            for how in NETWORKING_OFF {
                f.turn_networking_on();
                f.turn_networking_off(how);
                assert!(!connects(mode), "{mode:?}, {how}");
                // The drive's profile and host trust still decide what is asked.
                for (profile, trust) in TIGHTENED {
                    f.set(profile, trust);
                    assert_eq!(
                        f.decision(mode, "shell_exec", call.clone()),
                        (true, true),
                        "{mode:?}, {how}, {profile} {trust}"
                    );
                    assert!(!connects(mode), "{mode:?}, {how}, {profile} {trust}");
                }
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_command_planned_with_a_network_is_refused_once_networking_is_off() {
        if !can_contain() {
            return;
        }
        let f = fixture();
        let (listener, call) = f.connecting_call();
        for how in NETWORKING_OFF {
            f.turn_networking_on();
            // As a call that waited for approval.
            let prepared = f.prepare(PermissionMode::FullAccess, "shell_exec", call.clone());
            f.turn_networking_off(how);
            let refused = f
                .broker
                .execute(&prepared, PermitIssuer::Development)
                .unwrap_err();
            assert!(refused.contains("policy changed"), "{how}: {refused}");
            assert!(listener.accept().is_err(), "{how}");
        }
    }

    /// What is left in the folder process calls get their scratch space in.
    #[cfg(unix)]
    fn leftovers(f: &Fixture) -> Vec<std::ffi::OsString> {
        std::fs::read_dir(&f.broker.scratch)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect()
    }

    #[cfg(unix)]
    fn succeeded(output: ToolOutput) {
        assert_eq!(output.content["exit_code"], 0, "{}", output.content);
    }

    #[cfg(unix)]
    #[test]
    fn process_scratch_is_removed_after_success_and_failure() {
        let f = fixture();
        f.set(Profile::Autonomous, HostTrust::Known);
        let run = |arguments: Value| {
            let prepared = f.prepare(PermissionMode::FullAccess, "shell_exec", arguments);
            f.broker.execute(&prepared, PermitIssuer::Development)
        };
        // Read-only entries, as package caches leave them.
        let script = "test -d \"$HOME\" && mkdir -p \"$HOME/cache/pkg\" && \
                      echo kept > \"$HOME/cache/pkg/file\" && chmod -R a-w \"$HOME/cache\"";
        std::fs::write(f._workspace.path().join("fill-cache.sh"), script).unwrap();
        let from_file = json!({"program": "sh", "args": ["fill-cache.sh"]});
        let in_line = json!({"shell": true, "command": script});
        // The policy confines the second one, which not every host can do.
        assert_eq!(
            [&from_file, &in_line].map(|command| {
                f.decision(PermissionMode::FullAccess, "shell_exec", command.clone())
            }),
            [(false, false), (false, true)]
        );
        run(from_file).map(succeeded).unwrap();
        assert!(leftovers(&f).is_empty());
        if sandbox_can_contain(&f.broker.sandbox) {
            run(in_line).map(succeeded).unwrap();
        } else {
            let refused = run(in_line).unwrap_err();
            assert!(refused.contains("cannot be enforced"), "{refused}");
        }
        assert!(leftovers(&f).is_empty());

        let output = run(json!({"shell": true, "command": "exit 3"})).unwrap();
        assert_eq!(output.content["exit_code"], 3);
        assert!(leftovers(&f).is_empty());

        run(json!({"program": "aidex-no-such-program"})).unwrap_err();
        assert!(leftovers(&f).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn scratch_left_by_an_earlier_run_is_swept_without_following_links() {
        let f = fixture();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("keep"), "user data").unwrap();
        let call = f.broker.scratch.join("call_left");
        std::fs::create_dir_all(call.join("home")).unwrap();
        std::fs::write(call.join("home/history"), "old").unwrap();
        std::os::unix::fs::symlink(outside.path(), call.join("link")).unwrap();
        std::os::unix::fs::symlink(outside.path(), f.broker.scratch.join("top")).unwrap();
        f.broker.sweep_scratch().wait();
        assert!(leftovers(&f).is_empty());
        assert!(outside.path().join("keep").is_file());
    }
}
