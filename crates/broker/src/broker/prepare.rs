//! Planning and evaluation: tool contexts, policy (with project rules), dry runs.

use std::{fs, io::ErrorKind, sync::Arc};

use aidex_core::{EntityId, ServiceErrorCode, WorkspacePath};
use aidex_events::{EventKind, EventScope, redact_text};
use aidex_policy::{ApprovalScope, PROJECT_RULES_FILE, PolicySet, ProjectRules, Verdict};
use aidex_tools::{ProcessLauncher, ToolContext, ToolError, ToolPlan};
use aidex_workspace::{Access, ConfinedRoot};

use super::{Broker, NO_WORKSPACE};
use crate::{
    BrokerError, Explanation, ToolInvocation,
    approvals::{CardDiff, card},
    audit::{CallAudit, events_verdict},
    intent::{self, PrepareContext, Prepared, targets},
    workspaces::ResolvedWorkspace,
};

/// The one tool no policy action describes: it reads out a skill the user enabled.
const SKILL_LOAD: &str = "skill.load";

pub(super) fn generate(prefix: &str) -> Result<EntityId, BrokerError> {
    EntityId::generate(prefix)
        .map_err(|error| BrokerError::internal("cannot generate an id", error))
}

pub(super) fn session_scope(invocation: &ToolInvocation) -> EventScope {
    EventScope::session(
        invocation.workspace_id.clone(),
        invocation.session_id.clone(),
    )
}

/// Load `<workspace>/.aidex/rules.toml` through the confined root, with its text.
/// Repository content is untrusted, so the rules can only tighten; a file that cannot be
/// read safely or parsed denies every call in the workspace (fail closed).
pub(super) fn project_rules(root: &ConfinedRoot) -> Result<Option<(ProjectRules, String)>, String> {
    let path = WorkspacePath::new(PROJECT_RULES_FILE)
        .map_err(|_| format!("`{PROJECT_RULES_FILE}` is not a workspace path"))?;
    match root.resolve(&path, Access::Read) {
        Ok(absolute) => match fs::symlink_metadata(&absolute) {
            Ok(metadata) if metadata.is_file() => {
                let rules = ProjectRules::load(&absolute).map_err(|error| {
                    format!("project rules `{PROJECT_RULES_FILE}` are invalid: {error}")
                })?;
                let text = fs::read_to_string(&absolute)
                    .map_err(|error| format!("`{PROJECT_RULES_FILE}` cannot be read: {error}"))?;
                Ok(Some((rules, text)))
            }
            Ok(_) => Err(format!("`{PROJECT_RULES_FILE}` is not a regular file")),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("`{PROJECT_RULES_FILE}` cannot be read: {error}")),
        },
        Err(error) if error.reason() == "path_not_found" => Ok(None),
        Err(error) => Err(format!(
            "`{PROJECT_RULES_FILE}` cannot be read safely: {error}"
        )),
    }
}

/// What planning one call came to.
pub(super) enum Planned {
    /// Planned and judged; the verdict can still be a denial.
    Ready(Box<Prepared>),
    /// The broker refuses the call without a plan (calls of a conversation only).
    Refused { reason: String, rule: String },
    /// The tool cannot plan it.
    Invalid(ToolError),
}

impl Broker {
    /// Dry run: plan the invocation and evaluate policy, without executing,
    /// creating an approval, or recording events.
    pub fn explain(&self, invocation: &ToolInvocation) -> Result<Explanation, BrokerError> {
        self.descriptor(invocation)?;
        let workspace = self.resolve_for(invocation)?;
        let call_id = generate("call")?;
        let ctx = self.tool_context(
            invocation,
            &call_id,
            &workspace,
            &self.silent_audit(invocation),
        );
        let prepared = match self.plan_call(invocation, &ctx, &workspace)? {
            Planned::Ready(prepared) => *prepared,
            Planned::Refused { reason, .. } => {
                return Err(BrokerError::Tool {
                    code: ServiceErrorCode::PermissionDenied,
                    reason: "refused",
                    message: redact_text(&reason).into_owned(),
                });
            }
            Planned::Invalid(error) => {
                return Err(BrokerError::Tool {
                    code: error.code(),
                    reason: error.reason(),
                    message: redact_text(&error.to_string()).into_owned(),
                });
            }
        };
        let session_grant = match &prepared.combined.verdict {
            Verdict::RequireApproval { scope_options, .. }
                if invocation.conversation.is_none()
                    && scope_options.contains(&ApprovalScope::Session) =>
            {
                self.store
                    .find_grant(
                        &invocation.session_id,
                        &invocation.workspace_id,
                        invocation.tool_id.as_str(),
                        &prepared.grant.key,
                        &self.clock.now(),
                    )?
                    .map(|grant| grant.approval_id)
            }
            _ => None,
        };
        let sandbox_unavailable = if prepared.combined.verdict.is_deny() {
            None
        } else {
            self.sandbox_unavailable(&prepared, &workspace)
        };
        Ok(Explanation {
            tool_id: prepared.plan.tool_id().to_string(),
            summary: redact_text(prepared.plan.summary()).into_owned(),
            effect: card::effect(&prepared, &workspace),
            risk: prepared.plan.risk(),
            decision: prepared.combined.clone(),
            intents: prepared.decisions.clone(),
            session_grant,
            sandbox_unavailable,
            targets: targets(&prepared.plan, prepared.remote.as_ref()),
            diff_preview: prepared.plan.preview().map(CardDiff::from_preview),
            warnings: prepared.warnings.clone(),
        })
    }

    pub(super) fn tool_context(
        &self,
        invocation: &ToolInvocation,
        call_id: &EntityId,
        workspace: &ResolvedWorkspace,
        audit: &CallAudit,
    ) -> ToolContext {
        let launcher: Arc<dyn ProcessLauncher> = self.launcher.clone();
        ToolContext::new(
            invocation.session_id.clone(),
            invocation.workspace_id.clone(),
            call_id.clone(),
            Arc::new(workspace.root.clone()),
            Arc::clone(audit.sink()),
        )
        .with_limits(self.config.tool_limits.clone())
        .with_launcher(launcher)
        .with_cancel(invocation.cancel.clone().unwrap_or_default())
    }

    /// The workspace `invocation` works in. The tools only a conversation has need none.
    pub(super) fn resolve_for(
        &self,
        invocation: &ToolInvocation,
    ) -> Result<ResolvedWorkspace, BrokerError> {
        if invocation.workspace_id.as_str() == NO_WORKSPACE
            && self.only_conversations.contains(&invocation.tool_id)
        {
            return self.no_workspace();
        }
        self.workspaces.resolve(&invocation.workspace_id)
    }

    /// Plan `invocation` and judge the plan: by the policy, and for a call of a
    /// conversation also by its permission mode.
    pub(super) fn plan_call(
        &self,
        invocation: &ToolInvocation,
        ctx: &ToolContext,
        workspace: &ResolvedWorkspace,
    ) -> Result<Planned, BrokerError> {
        let plan = || {
            self.registry
                .plan(ctx, &invocation.tool_id, invocation.input.clone())
        };
        let Some(conversation) = &invocation.conversation else {
            return Ok(match plan() {
                Ok(plan) => Planned::Ready(Box::new(self.prepare(invocation, workspace, plan)?)),
                Err(error) => Planned::Invalid(error),
            });
        };
        let guard = |error| self.guard_error(invocation, conversation, workspace, error);
        if invocation.tool_id.as_str() == "fs.delete" {
            match self.check_delete(&workspace.root, &invocation.input) {
                Ok(()) => {}
                Err(Planned::Invalid(error)) => return Ok(guard(error)),
                Err(refused) => return Ok(refused),
            }
        }
        let plan = match plan() {
            Ok(plan) => plan,
            Err(error) => return Ok(guard(error)),
        };
        if let Some(refused) = Self::network_off(conversation, &plan) {
            return Ok(refused);
        }
        let mut prepared = self.prepare(invocation, workspace, plan)?;
        self.hold_to_mode(conversation, &mut prepared);
        Ok(Planned::Ready(Box::new(prepared)))
    }

    /// Enrich and evaluate a plan under the current policy, project rules included.
    fn prepare(
        &self,
        invocation: &ToolInvocation,
        workspace: &ResolvedWorkspace,
        plan: ToolPlan,
    ) -> Result<Prepared, BrokerError> {
        let current = invocation
            .conversation
            .as_ref()
            .map(|conversation| self.policy_for(conversation, plan.tool_id()));
        let (documents, evaluation) = match &current {
            Some(policy) => (policy.documents.clone(), policy.evaluation.clone()),
            None => {
                let state = self.policy_state();
                (state.documents.clone(), state.settings.context())
            }
        };
        let mut failure = None;
        let base = documents.unwrap_or_else(|error| {
            failure = Some((
                "broker:policy:documents",
                format!("policy documents failed to load, so every call is denied: {error}"),
            ));
            Arc::new(PolicySet::new())
        });
        let mut project = None;
        let policies = match project_rules(&workspace.root) {
            Ok(None) => base,
            Ok(Some((rules, text))) => {
                let mut set = (*base).clone();
                set.set_project_rules(workspace.id.clone(), rules);
                project = Some(text);
                Arc::new(set)
            }
            Err(message) => {
                failure.get_or_insert(("broker:project:rules", message));
                base
            }
        };
        let only_here = self.only_conversations.contains(plan.tool_id());
        let mut prepared = intent::prepare(
            plan,
            &PrepareContext {
                invocation,
                workspace,
                protected: &self.config.protected_paths,
                policy_dirs: &self.config.policy_paths,
                // A conversation's push runs without the user's stored credentials.
                secrets: invocation.conversation.is_none().then_some(&self.secrets),
                policies: &policies,
                evaluation: &evaluation,
                can_contain: self.launcher.can_contain(),
                switched_on: only_here && invocation.tool_id.as_str() == SKILL_LOAD,
            },
        )?;
        prepared.policy_stamp = current.map(|policy| policy.stamp(project.as_deref()));
        if let Some((rule, reason)) = failure {
            prepared.combined.verdict = Verdict::Deny;
            prepared.combined.rule = rule.to_owned();
            prepared.combined.reason = reason;
        }
        Ok(prepared)
    }

    pub(super) fn record_decisions(
        &self,
        audit: &CallAudit,
        prepared: &Prepared,
    ) -> Result<(), BrokerError> {
        for entry in &prepared.decisions {
            audit.before(EventKind::PolicyDecision {
                intent_id: entry.intent_id.clone(),
                decision: events_verdict(&entry.decision.verdict),
                rule: entry.decision.rule.to_string(),
            })?;
        }
        Ok(())
    }
}
