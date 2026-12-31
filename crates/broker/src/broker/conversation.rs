//! What is different for the calls of a conversation ([`Conversation`]).

use std::{fs, path::Path, sync::Arc, time::Duration};

use aidex_core::{EntityId, ServiceErrorCode, WorkspacePath};
use aidex_events::RiskLevel;
use aidex_policy::{
    Action, ApprovalScope, EvaluationContext, HostTrust, Intent, ModelLocality, NetworkMode,
    PolicySet, PrivacyMode, Profile, SandboxLevel, Verdict, evaluate,
};
use aidex_tools::{
    InputError, PermitIssuer, ProcessLauncher, ToolError, ToolId, ToolOutput, ToolPlan,
};
use aidex_workspace::{Access, ConfinedRoot};
use serde_json::{Value, json};

use super::{
    Broker,
    execute::plan_failure,
    prepare::{Planned, generate, project_rules},
};
use crate::{
    Autonomy, BrokerError, BrokerOutcome, Conversation, FailureStage, ToolFailure, ToolInvocation,
    audit::CallAudit,
    digest::digest,
    intent::{Prepared, protect},
    workspaces::ResolvedWorkspace,
};

/// The workspace id of a conversation that has no workspace.
pub const NO_WORKSPACE: &str = "workspace_chat";

/// The rules (`rule` of [`BrokerOutcome::Denied`]) a conversation's call can be refused
/// or asked about by besides those of the policy.
pub mod rules {
    /// The permission mode asks before the call.
    pub const PERMISSION_MODE: &str = "broker:conversation:permission-mode";
    /// The policy or the drive's settings changed while the call waited.
    pub const POLICY_CHANGED: &str = "broker:conversation:policy-changed";
    /// Why the call cannot be planned would tell about a file the agent may not read.
    pub const PROTECTED_PATH: &str = "broker:conversation:protected-path";
    /// Nothing may reach the network now.
    pub const NETWORK_OFF: &str = "broker:conversation:network-off";
    /// The policy asks before the request, and a request cannot wait for an answer.
    pub const NETWORK_APPROVAL: &str = "broker:conversation:network-approval";
    /// The policy limits how often the tool runs.
    pub const RATE_LIMITED: &str = "broker:conversation:rate-limited";
    /// Only single regular files are deleted.
    pub const DELETE: &str = "broker:conversation:delete";
    /// The conversation's owner refused the call.
    pub const HOST: &str = "broker:conversation:host";
    /// This host cannot confine the call as it must be.
    pub const SANDBOX_UNAVAILABLE: &str = "broker:sandbox:unavailable";
}

/// How long an approval waits that only the permission mode asks for. One the policy
/// asks for waits as long as the policy says.
const MODE_APPROVAL_EXPIRY: Duration = Duration::from_secs(24 * 60 * 60);

/// Something a conversation does besides calling a tool.
#[derive(Clone, Debug)]
pub struct ConversationAction {
    pub session_id: EntityId,
    pub workspace_id: Option<EntityId>,
    pub autonomy: Autonomy,
    pub action: Action,
    /// Where the model runs, for [`Action::ModelInvoke`].
    pub locality: Option<ModelLocality>,
    /// The action connects through [`crate::ModelEgress`], which judges the drive's
    /// settings against the host it dials; judging them here too, where the host is not
    /// known, would refuse what that gate allows.
    pub gated: bool,
}

/// The profile a permission mode is evaluated under.
fn profile_for(autonomy: Autonomy) -> Profile {
    if autonomy == Autonomy::FullAccess {
        Profile::Autonomous
    } else {
        Profile::Balanced
    }
}

/// Whether the caller can correct a call whose planning failed with `error`: errors
/// about its own input or the state of the workspace, but not paths outside the
/// workspace, forbidden or linked targets, and malformed paths.
pub(super) fn correctable(error: &ToolError) -> bool {
    match error {
        ToolError::InvalidInput { reason, .. } => *reason != InputError::InvalidPath,
        ToolError::UnknownTool(_)
        | ToolError::NotFound { .. }
        | ToolError::WrongKind { .. }
        | ToolError::TooLarge { .. }
        | ToolError::Conflict { .. }
        | ToolError::PatchFailed { .. } => true,
        _ => false,
    }
}

/// The names and contents of the policy documents in `dir`.
fn document_files(dir: &Path) -> std::io::Result<Value> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("toml"))
        {
            files.push(path);
        }
    }
    files.sort();
    files
        .iter()
        .map(|path| {
            Ok(json!([
                path.file_name().unwrap_or_default().to_string_lossy(),
                String::from_utf8_lossy(&fs::read(path)?),
            ]))
        })
        .collect::<std::io::Result<Vec<_>>>()
        .map(Value::Array)
}

/// The policy a call of a conversation is judged by, read for that call.
pub(super) struct CurrentPolicy {
    pub documents: Result<Arc<PolicySet>, String>,
    pub evaluation: EvaluationContext,
    files: Value,
}

impl CurrentPolicy {
    /// What an approval was asked under; `project` are the workspace's own rules.
    pub fn stamp(&self, project: Option<&str>) -> String {
        digest(
            "aidex-broker.policy.v1",
            &json!({
                "documents": self.files,
                "project": project,
                "settings": format!("{:?}", self.evaluation),
            }),
        )
    }
}

impl Broker {
    /// Whether `approval_id` waits for a decision in a conversation of this process.
    pub fn in_conversation(&self, approval_id: &EntityId) -> bool {
        self.pending()
            .get(approval_id)
            .is_some_and(|call| call.invocation.conversation.is_some())
    }

    /// Record a call whose arguments cannot be passed on (they are not JSON). It is
    /// refused as input the caller can correct, and nothing runs.
    pub fn reject(
        &self,
        invocation: &ToolInvocation,
        message: &str,
    ) -> Result<BrokerOutcome, BrokerError> {
        self.emergency.check()?;
        let call_id = match &invocation.call_id {
            Some(id) => id.clone(),
            None => generate("call")?,
        };
        let risk = self.descriptor(invocation)?.risk.base_risk;
        let failure = ToolFailure {
            reason: "invalid_input".into(),
            code: ServiceErrorCode::InvalidArgument,
            message: message.to_owned(),
            stage: FailureStage::Correctable,
        };
        self.plan_failed(
            &self.call_audit(invocation),
            invocation,
            call_id,
            risk,
            failure,
            true,
        )
    }

    /// Whether the conversation may perform `action` now; the reason when not. During an
    /// emergency stop it may do nothing, wherever its model runs. An action the policy
    /// would ask about, or limit, is refused: nothing here can wait for an answer.
    pub fn authorize(&self, action: &ConversationAction) -> Result<(), String> {
        self.emergency.check().map_err(|error| error.to_string())?;
        let workspace = action
            .workspace_id
            .as_ref()
            .map(|id| self.workspaces.resolve(id))
            .transpose()
            .map_err(|error| error.to_string())?;
        let policy = self.current_policy(Some(action.autonomy));
        let mut documents = (*policy.documents?).clone();
        if let Some(workspace) = &workspace
            && let Some((rules, _)) = project_rules(&workspace.root)?
        {
            documents.set_project_rules(workspace.id.clone(), rules);
        }
        let context = if action.gated {
            EvaluationContext::new(
                profile_for(action.autonomy),
                PrivacyMode::Hybrid,
                HostTrust::Trusted,
                NetworkMode::Unrestricted,
            )
        } else {
            let mut context = policy.evaluation;
            // No destination is named here, and the normal network mode asks about every
            // unnamed one. The stricter modes still refuse.
            if context.effective_network_mode() == NetworkMode::Normal {
                context.network_mode = NetworkMode::Unrestricted;
            }
            context
        };
        let mut intent = Intent::new(
            action.action,
            action.session_id.clone(),
            "native execution action",
        );
        intent.workspace_id = action.workspace_id.clone();
        intent.attributes.model_locality = action.locality;
        let decision = evaluate(&documents, &context, &intent);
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

    /// Run a read-only call for the conversation itself (its automatic context), not for
    /// its agent. It is judged like the agent's own call and refused when that would be
    /// refused or asked about. It publishes no events.
    pub fn read_for_conversation(
        &self,
        invocation: &ToolInvocation,
    ) -> Result<ToolOutput, BrokerError> {
        self.emergency.check()?;
        let refused = |reason: String| BrokerError::InvalidRequest(reason);
        if !self.descriptor(invocation)?.risk.is_read_only() {
            return Err(refused(
                "automatic context accepts read-only tools only".into(),
            ));
        }
        let call_id = generate("call")?;
        let audit = self.silent_audit(invocation);
        let workspace = self.resolve_for(invocation)?;
        let ctx = self.tool_context(invocation, &call_id, &workspace, &audit);
        let prepared = match self.plan_call(invocation, &ctx, &workspace)? {
            Planned::Ready(prepared) => *prepared,
            Planned::Refused { reason, .. } => return Err(refused(reason)),
            Planned::Invalid(error) => return Err(refused(error.to_string())),
        };
        match &prepared.combined.verdict {
            Verdict::Deny => return Err(refused(prepared.combined.reason.clone())),
            Verdict::RequireApproval { .. } => {
                return Err(refused(
                    "automatic context read requires an approval".into(),
                ));
            }
            _ => {}
        }
        let issuer = PermitIssuer::Policy {
            rule: prepared.combined.rule.clone(),
        };
        match self.execute(&ctx, &workspace, prepared, issuer, &audit)? {
            BrokerOutcome::Completed { output, .. } => Ok(output),
            BrokerOutcome::Denied { reason, .. } => Err(refused(reason)),
            BrokerOutcome::Failed { failure, .. } => Err(refused(failure.message)),
            BrokerOutcome::PendingApproval { .. } => Err(refused("the read did not finish".into())),
        }
    }

    /// Put a file of a conversation back as the local user asked (the undo of an edit).
    /// `decision` names what they decided, so nothing asks again; what the policy denies
    /// stays denied. Accepts `fs.write` and `fs.delete` by the user only.
    pub fn restore_for_user(
        &self,
        invocation: &ToolInvocation,
        decision: &EntityId,
    ) -> Result<BrokerOutcome, BrokerError> {
        self.emergency.check()?;
        if !invocation.origin.is_local_user()
            || invocation.conversation.is_none()
            || !matches!(invocation.tool_id.as_str(), "fs.write" | "fs.delete")
        {
            return Err(BrokerError::InvalidRequest(
                "only the user puts files of a conversation back".into(),
            ));
        }
        let call_id = match &invocation.call_id {
            Some(id) => id.clone(),
            None => generate("call")?,
        };
        let audit = self.call_audit(invocation);
        let risk = self.descriptor(invocation)?.risk.base_risk;
        let workspace = self.resolve_for(invocation)?;
        let ctx = self.tool_context(invocation, &call_id, &workspace, &audit);
        let prepared = match self.plan_call(invocation, &ctx, &workspace)? {
            Planned::Ready(prepared) => *prepared,
            Planned::Refused { reason, rule } => {
                return self.refuse(&audit, invocation, call_id, risk, reason, rule);
            }
            Planned::Invalid(error) => {
                let failure = plan_failure(&error);
                return self.plan_failed(&audit, invocation, call_id, risk, failure, true);
            }
        };
        self.requested(&audit, &call_id, &prepared)?;
        if prepared.combined.verdict.is_deny() {
            let reason = prepared.combined.reason.clone();
            let rule = prepared.combined.rule.clone();
            return self.deny(&audit, call_id, reason, rule);
        }
        let issuer = PermitIssuer::Approval {
            approval_id: decision.clone(),
        };
        self.execute(&ctx, &workspace, prepared, issuer, &audit)
    }

    /// Cancel every running call of a conversation and wait until their processes have
    /// ended, at most `limit`. `false` when one is still running.
    pub fn cancel_conversations(&self, limit: Duration) -> bool {
        for call in self.active().values().filter(|call| call.conversation) {
            call.cancel.cancel();
        }
        self.launcher.conversations_ended(limit)
    }

    /// The policy documents as they are now, and the drive's settings under the
    /// permission mode `autonomy` (`None`: as they are). The stricter of the drive's
    /// profile and the one the mode asks for holds. Balanced is every drive's default,
    /// so only the safe and offline-secure profiles hold back full access.
    pub(super) fn current_policy(&self, autonomy: Option<Autonomy>) -> CurrentPolicy {
        let mut evaluation = match &self.conversation_settings {
            Some(settings) => settings(),
            None => self.policy_state().settings.context(),
        };
        if let Some(asked) = autonomy.map(profile_for) {
            evaluation.profile =
                if asked == Profile::Autonomous && evaluation.profile == Profile::Balanced {
                    asked
                } else {
                    Profile::stricter(asked, evaluation.profile)
                };
        }
        let dir = self.config.policies_dir.as_deref();
        let (files, documents) = match dir.map(document_files).transpose() {
            Ok(files) => (files.unwrap_or_default(), super::load_documents(dir)),
            Err(error) => (Value::Null, Err(error.to_string())),
        };
        CurrentPolicy {
            documents,
            evaluation,
            files,
        }
    }

    /// The policy for one call of `conversation`. The tools only a conversation has are
    /// judged by the drive's own settings: no mode loosens what a server or the web is
    /// allowed.
    pub(super) fn policy_for(&self, conversation: &Conversation, tool: &ToolId) -> CurrentPolicy {
        self.current_policy(
            (!self.only_conversations.contains(tool)).then_some(conversation.autonomy),
        )
    }

    /// The folder the tools of a conversation without a workspace are given. It stays
    /// empty: those tools work on no files.
    pub(super) fn no_workspace(&self) -> Result<ResolvedWorkspace, BrokerError> {
        let path = self.launcher.scratch_root().join("no-workspace");
        fs::create_dir_all(&path)
            .map_err(|error| BrokerError::internal("cannot create a folder", error))?;
        Ok(ResolvedWorkspace {
            id: EntityId::new(NO_WORKSPACE)
                .map_err(|error| BrokerError::internal("workspace id", error))?,
            name: "No workspace".into(),
            root: ConfinedRoot::new(&path)?,
        })
    }

    /// An agent deletes single regular files only, whatever the tool could do.
    pub(super) fn check_delete(&self, root: &ConfinedRoot, input: &Value) -> Result<(), Planned> {
        let refused = |reason: &str| Planned::Refused {
            reason: reason.to_owned(),
            rule: rules::DELETE.to_owned(),
        };
        if input
            .get("recursive")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err(refused(
                "native deletion never removes directories recursively",
            ));
        }
        // Anything else that is wrong with the input is the tool's to say.
        let Some(raw) = input.get("path").and_then(Value::as_str) else {
            return Ok(());
        };
        let Ok(path) = WorkspacePath::new(raw) else {
            return Ok(());
        };
        let Ok(absolute) = root.resolve(&path, Access::Create) else {
            return Ok(());
        };
        match fs::symlink_metadata(&absolute) {
            Ok(metadata) if metadata.is_file() => Ok(()),
            Ok(metadata) if metadata.is_dir() => Err(Planned::Invalid(ToolError::WrongKind {
                path: raw.to_owned(),
                expected: "regular file",
                found: "directory",
            })),
            Ok(_) => Err(refused(
                "native deletion requires a regular file; links and special files are refused",
            )),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Err(Planned::Invalid(ToolError::NotFound {
                    path: raw.to_owned(),
                }))
            }
            Err(error) => Err(refused(&error.to_string())),
        }
    }

    /// `error`, unless the caller could correct it and it is about a path the agent may
    /// not read. A planning error's text (a patch that does not apply, how often a
    /// string occurs, a missing file, the wrong kind of entry) tells what is, or is not,
    /// in the file, so it is passed on only when policy lets the conversation read the
    /// call's `path` without an approval and does not deny the tool's own action there.
    /// Errors of calls without a `path` are kept.
    pub(super) fn guard_error(
        &self,
        invocation: &ToolInvocation,
        conversation: &Conversation,
        workspace: &ResolvedWorkspace,
        error: ToolError,
    ) -> Planned {
        let path = invocation.input.get("path").and_then(Value::as_str);
        let (true, Some(path)) = (correctable(&error), path) else {
            return Planned::Invalid(error);
        };
        match self.readable(invocation, conversation, workspace, path) {
            Ok(()) => Planned::Invalid(error),
            Err((reason, rule)) => Planned::Refused { reason, rule },
        }
    }

    /// Whether policy lets the conversation read `path` without an approval, and does
    /// not deny the tool's own action there.
    fn readable(
        &self,
        invocation: &ToolInvocation,
        conversation: &Conversation,
        workspace: &ResolvedWorkspace,
        path: &str,
    ) -> Result<(), (String, String)> {
        let protected = || {
            (
                "the call could not be planned for a protected path".to_owned(),
                rules::PROTECTED_PATH.to_owned(),
            )
        };
        let mut scopes =
            aidex_tools::path_scopes(&workspace.root, path).map_err(|_| protected())?;
        for scope in &mut scopes {
            protect(scope, &self.config.protected_paths);
        }
        let own = self
            .registry
            .descriptor(&invocation.tool_id)
            .map(|descriptor| descriptor.risk.action)
            .ok_or_else(protected)?;
        let policy = self.policy_for(conversation, &invocation.tool_id);
        let failed = |rule: &str, reason: String| (reason, rule.to_owned());
        let mut documents = match policy.documents {
            Ok(documents) => (*documents).clone(),
            Err(error) => return Err(failed("broker:policy:documents", error)),
        };
        if let Some((rules, _)) =
            project_rules(&workspace.root).map_err(|error| failed("broker:project:rules", error))?
        {
            documents.set_project_rules(workspace.id.clone(), rules);
        }
        let decide = |action| {
            let mut intent = Intent::new(
                action,
                invocation.session_id.clone(),
                "check a planning error",
            )
            .with_workspace(workspace.id.clone())
            .with_tool(invocation.tool_id.entity_id().clone());
            intent.attributes.paths = scopes.clone();
            evaluate(&documents, &policy.evaluation, &intent)
        };
        let read = decide(Action::FsRead);
        for decision in [&read, &decide(own)] {
            if decision.verdict.is_deny() {
                return Err((decision.reason.clone(), decision.rule.to_string()));
            }
        }
        if read.verdict.requires_approval() || read.rate_limit.is_some() {
            return Err(protected());
        }
        Ok(())
    }

    /// Hold `prepared` to what the conversation's permission mode allows. This only ever
    /// adds a refusal, an approval, or isolation.
    pub(super) fn hold_to_mode(&self, conversation: &Conversation, prepared: &mut Prepared) {
        let plan = &prepared.plan;
        let combined = &mut prepared.combined;
        if combined.verdict.is_deny() {
            return;
        }
        let tool = plan.tool_id();
        let only_here = self.only_conversations.contains(tool);
        let refusal = if combined.rate_limit.is_some()
            && (!only_here || plan.action() == Action::McpCall)
        {
            Some((
                rules::RATE_LIMITED,
                "rate-limited tools are unavailable in conversations".to_owned(),
            ))
        } else if plan.action() == Action::NetworkRequest && combined.verdict.requires_approval() {
            let host = plan
                .facts()
                .network
                .as_ref()
                .and_then(|network| network.targets.first())
                .map_or_else(
                    || "this address".to_owned(),
                    |target| target.host().to_owned(),
                );
            Some((
                rules::NETWORK_APPROVAL,
                format!(
                    "web requests to {host} need approval under the current policy ({}); the \
                     user can add a policy rule allowing network.request for {host} or change \
                     the network mode",
                    combined.rule
                ),
            ))
        } else {
            None
        };
        if let Some((rule, reason)) = refusal {
            combined.verdict = Verdict::Deny;
            combined.rule = rule.to_owned();
            combined.reason = reason;
            return;
        }

        let full_access = conversation.autonomy == Autonomy::FullAccess;
        // Full access explicitly opts into commands with the user's own rights. Other
        // modes confine them, and fail closed where the host cannot.
        let confine = tool.as_str() == "shell.exec" && !full_access;
        // Classification misses programs that use the network; the sandbox does not.
        let cut_off = plan.facts().command.is_some()
            && self.launcher.can_contain()
            && conversation.host.network_blocked().is_some();
        if confine || cut_off {
            combined.sandbox = combined.sandbox.max(SandboxLevel::Restricted);
        }

        let read_only = self
            .registry
            .descriptor(tool)
            .is_some_and(|descriptor| descriptor.risk.is_read_only());
        let by_mode = !only_here
            && !read_only
            && match conversation.autonomy {
                Autonomy::Supervised | Autonomy::Auto => true,
                Autonomy::AutoAcceptEdits => !matches!(tool.as_str(), "fs.write" | "fs.patch"),
                Autonomy::FullAccess => false,
            };
        let asks = conversation.ask || by_mode || tool.as_str() == "fs.delete";
        match &mut combined.verdict {
            Verdict::RequireApproval { scope_options, .. } => {
                *scope_options = vec![ApprovalScope::Once];
            }
            verdict if asks => {
                *verdict = Verdict::RequireApproval {
                    scope_options: vec![ApprovalScope::Once],
                    expires_in: MODE_APPROVAL_EXPIRY,
                };
                combined.rule = rules::PERMISSION_MODE.to_owned();
                combined.reason = "the conversation's permission mode asks before this".into();
            }
            verdict @ Verdict::Allow if combined.sandbox >= SandboxLevel::Restricted => {
                *verdict = Verdict::Sandbox {
                    level: combined.sandbox,
                };
            }
            _ => {}
        }
    }

    /// Record a call that is refused before it could be planned.
    pub(super) fn refuse(
        &self,
        audit: &CallAudit,
        invocation: &ToolInvocation,
        call_id: EntityId,
        risk: RiskLevel,
        reason: String,
        rule: String,
    ) -> Result<BrokerOutcome, BrokerError> {
        self.rejected_request(audit, invocation, &call_id, risk)?;
        self.deny(audit, call_id, reason, rule)
    }

    /// `plan` reaches the network while nothing may.
    pub(super) fn network_off(conversation: &Conversation, plan: &ToolPlan) -> Option<Planned> {
        plan.facts().network.as_ref()?;
        let reason = conversation.host.network_blocked()?;
        Some(Planned::Refused {
            reason: format!("network access is unavailable ({reason})"),
            rule: rules::NETWORK_OFF.to_owned(),
        })
    }
}
