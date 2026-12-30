//! The native agent's side of the execution broker (`aidex-broker`).
//!
//! The broker plans, judges, asks about, and runs every tool call. This module
//! names the calls and keeps their private side in the encrypted conversation:
//! the arguments and preview an approval shows, the contents a checkpoint
//! needs, the results, and what each outcome means for the run.
use crate::{
    NativeEngine,
    engine::relock,
    extensions::Extensions,
    native_tools::{ExtTool, Resolved},
};
use aidex_broker::{
    ApprovalRefusal, Autonomy, BrokerError, BrokerOutcome, Conversation, ConversationAction,
    ConversationHost, FailureStage, NO_WORKSPACE, Origin, ToolFailure, ToolInvocation,
    approvals::{ApprovalCard, ApprovalRecord, ApprovalState},
    rules,
};
use aidex_core::{CancelToken, EntityId, WorkspacePath};
use aidex_native_sessions::{
    Approval, ApprovalReview, Checkpoint, PermissionMode, Run, RunStatus, SessionConfig,
    SessionDetail, digest,
};
use aidex_providers::ToolCall;
use aidex_tools::{ToolContext, ToolId, ToolOutput, ToolPlan};
use aidex_workspace::{Access, ConfinedRoot};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{Arc, Mutex, Weak},
};

/// Largest file a checkpoint keeps the earlier contents of.
const MAX_CHECKPOINT_BYTES: usize = 4 * 1024 * 1024;
/// Longest failure text of a harness-level tool passed to the model.
const MAX_FAILURE_TEXT: usize = 4096;
/// The error of a call whose run was cancelled.
const RUN_CANCELLED: &str = "run cancelled";

pub(crate) fn entity(id: &str) -> Result<EntityId, String> {
    EntityId::new(id).map_err(|error| error.to_string())
}

fn autonomy(mode: PermissionMode) -> Autonomy {
    match mode {
        PermissionMode::Supervised => Autonomy::Supervised,
        PermissionMode::AutoAcceptEdits => Autonomy::AutoAcceptEdits,
        PermissionMode::Auto => Autonomy::Auto,
        PermissionMode::FullAccess => Autonomy::FullAccess,
    }
}

/// The digest of the file at `path` as checkpoints record it, `absent` when
/// there is none.
pub(crate) fn file_digest(path: &Path) -> Result<String, String> {
    if path.exists() {
        Ok(digest(&std::fs::read(path).map_err(|e| e.to_string())?))
    } else {
        Ok("absent".into())
    }
}

/// What the conversation keeps of `card` besides the arguments and preview.
fn review(card: &ApprovalCard) -> ApprovalReview {
    let workspace = (card.workspace_id.as_str() != NO_WORKSPACE).then_some(card);
    ApprovalReview {
        risk: card.risk,
        effect: card.effect.clone(),
        workspace_id: workspace.map(|card| card.workspace_id.to_string()),
        workspace_name: workspace.map(|card| card.workspace_name.clone()),
        scope_options: card
            .scope_options
            .iter()
            .map(|scope| match scope {
                aidex_policy::ApprovalScope::Once => aidex_events::ApprovalScope::Once,
                aidex_policy::ApprovalScope::Session => aidex_events::ApprovalScope::Session,
            })
            .collect(),
    }
}

/// What the latest plan of a call says that only the conversation keeps.
#[derive(Default)]
struct PlannedCall {
    arguments: Value,
    preview: Option<Value>,
    root: Option<Arc<ConfinedRoot>>,
    /// The files the call writes, with their contents before it.
    before: Vec<(String, Option<String>)>,
}

/// One call of a run, as the broker tells the run about it.
pub(crate) struct RunCall {
    me: Weak<RunCall>,
    engine: Weak<NativeEngine>,
    session: String,
    run: String,
    call: ToolCall,
    tool_id: ToolId,
    call_id: EntityId,
    /// Ends the call; shared with the run's thread.
    pub(crate) cancel: CancelToken,
    /// The harness-level tool it calls; `None` for a workspace tool.
    resolved: Option<Resolved>,
    planned: Mutex<PlannedCall>,
    /// What the user is asked, which the broker's own record leaves out.
    card: Mutex<Option<ApprovalCard>>,
}

impl RunCall {
    fn engine(&self) -> Result<Arc<NativeEngine>, String> {
        self.engine
            .upgrade()
            .ok_or_else(|| "the native agent has stopped".into())
    }
}

/// The contents of every file `plan` writes, before it runs.
fn contents_before(
    root: &ConfinedRoot,
    plan: &ToolPlan,
) -> Result<Vec<(String, Option<String>)>, String> {
    plan.facts()
        .write_paths()
        .map(|target| {
            let path = WorkspacePath::new(&target.path).map_err(|e| e.to_string())?;
            let absolute = root
                .resolve(&path, Access::Create)
                .map_err(|e| e.to_string())?;
            if !absolute.exists() {
                return Ok((target.path.clone(), None));
            }
            let bytes = std::fs::read(&absolute).map_err(|e| e.to_string())?;
            if bytes.len() > MAX_CHECKPOINT_BYTES {
                return Err("checkpoint file exceeds size bound".into());
            }
            let text = String::from_utf8(bytes)
                .map_err(|_| "checkpoint supports UTF-8 files only".to_string())?;
            Ok((target.path.clone(), Some(text)))
        })
        .collect()
}

impl ConversationHost for RunCall {
    fn network_blocked(&self) -> Option<String> {
        match self.engine() {
            Ok(engine) => engine.extensions.network().blocked,
            Err(stopped) => Some(stopped),
        }
    }

    fn planned(&self, ctx: &ToolContext, plan: &ToolPlan) -> Result<(), String> {
        let engine = self.engine()?;
        if self.cancel.is_stopped() || engine.store.run(&self.run)?.status == RunStatus::Cancelled {
            return Err(RUN_CANCELLED.into());
        }
        let input = plan.input();
        let planned = match &self.resolved {
            Some(resolved) => PlannedCall {
                arguments: match resolved.tool {
                    ExtTool::Mcp => input["arguments"].clone(),
                    _ => input.clone(),
                },
                preview: resolved.preview(input),
                ..PlannedCall::default()
            },
            None => PlannedCall {
                arguments: input.clone(),
                preview: match &plan.facts().push {
                    // The call names only a remote; show where it leads.
                    Some(push) => Some(json!({"tool": "git.push", "destination": push})),
                    None => plan
                        .preview()
                        .map(serde_json::to_value)
                        .transpose()
                        .map_err(|e| e.to_string())?,
                },
                root: Some(Arc::clone(&ctx.root)),
                before: contents_before(&ctx.root, plan)?,
            },
        };
        *relock(&self.planned) = planned;
        Ok(())
    }

    /// Park the run until the user decides.
    ///
    /// The run keeps its live entry until its thread ends, marked no longer
    /// executing before the pause is saved: reconciliation never finds the
    /// running run without an entry, and an approval answered as soon as it
    /// is saved relaunches the run (taking the entry over) instead of finding
    /// it still executing. The call is held before the approval can be read,
    /// and the pause is saved only for a run that is still running and not
    /// stopped, so a run cancelled or interrupted meanwhile keeps that state
    /// (or, when its stop could not be saved, settles as stopped) and its
    /// call is dropped.
    fn waiting(&self, card: &ApprovalCard, fingerprint: &str) -> Result<(), String> {
        let engine = self.engine()?;
        let id = card.approval_id.to_string();
        let approval = {
            let planned = relock(&self.planned);
            Approval {
                id: id.clone(),
                run_id: self.run.clone(),
                tool_name: self.call.name.clone(),
                arguments: planned.arguments.clone(),
                fingerprint: fingerprint.into(),
                status: "pending".into(),
                expires_at: Some(card.expires_at.clone()),
                review: Some(review(card)),
                runtime_id: None,
                runtime_request_id: None,
                runtime_ref: None,
                preview: planned.preview.clone(),
            }
        };
        *relock(&self.card) = Some(card.clone());
        let held = self.me.upgrade().ok_or("the call has ended")?;
        relock(&engine.pending).insert(id.clone(), held);
        let tokens = relock(&engine.live).get_mut(&self.run).map(|live| {
            live.executing = false;
            (live.provider.clone(), live.tool.clone())
        });
        let saved = engine.store.update(&self.session, |s| {
            let run = s
                .runs
                .iter_mut()
                .find(|r| r.id == self.run)
                .ok_or("run not found")?;
            // A stop whose state could not be saved (the vault locked and
            // was unlocked again) leaves the run running with its tokens
            // cancelled; it is not paused either.
            let stopped = tokens
                .as_ref()
                .is_some_and(|(provider, tool)| provider.is_stopped() || tool.is_cancelled());
            if run.status != RunStatus::Running || stopped {
                return Err("run stopped before its approval was requested".into());
            }
            run.status = RunStatus::WaitingApproval;
            s.approvals.push(approval.clone());
            Ok(())
        });
        if saved.is_err() {
            relock(&engine.pending).remove(&id);
        }
        saved
    }

    fn settled(&self, record: &ApprovalRecord) -> Result<(), String> {
        let engine = self.engine()?;
        let id = record.approval_id.as_str();
        match &record.state {
            ApprovalState::Approved { .. } => engine.record_answer(&self.session, id, true),
            ApprovalState::Denied { .. } => engine.record_answer(&self.session, id, false),
            _ => engine.request_ended(&self.session, &self.run, record),
        }
    }
}

/// The host of calls the conversation or its user makes, not its agent: they
/// ask nothing and keep nothing.
struct OwnCall(Arc<dyn Extensions>);

impl ConversationHost for OwnCall {
    fn network_blocked(&self) -> Option<String> {
        self.0.network().blocked
    }

    fn planned(&self, _ctx: &ToolContext, _plan: &ToolPlan) -> Result<(), String> {
        Ok(())
    }

    fn waiting(&self, _card: &ApprovalCard, _fingerprint: &str) -> Result<(), String> {
        Err("nobody waits for an answer to this call".into())
    }

    fn settled(&self, _record: &ApprovalRecord) -> Result<(), String> {
        Ok(())
    }
}

/// The result the model gets for a call that did not start and that it can
/// make differently.
fn not_started(code: &str, message: &str) -> String {
    json!({
        "is_error": true,
        "code": code,
        "message": aidex_events::redact_text(message),
        "effect": "not_started",
    })
    .to_string()
}

/// Whether a refusal by `rule` came from the drive's policy or settings, and
/// not from a check that holds under any of them.
fn of_policy(rule: &str) -> bool {
    !matches!(
        rule,
        rules::POLICY_CHANGED
            | rules::PROTECTED_PATH
            | rules::NETWORK_APPROVAL
            | rules::NETWORK_OFF
            | rules::RATE_LIMITED
            | rules::DELETE
            | rules::HOST
            | rules::SANDBOX_UNAVAILABLE
    )
}

impl NativeEngine {
    /// Whether the conversation may do `action` (besides calling a tool) now.
    pub(crate) fn authorize(
        &self,
        session: &str,
        config: &SessionConfig,
        action: aidex_policy::Action,
        locality: Option<aidex_policy::ModelLocality>,
    ) -> Result<(), String> {
        self.broker.authorize(&ConversationAction {
            session_id: entity(session)?,
            workspace_id: config.workspace_id.as_deref().map(entity).transpose()?,
            autonomy: autonomy(config.permission_mode),
            action,
            locality,
            // External runtimes dial for themselves; a native provider's
            // client passes the egress gate, which knows the host.
            gated: action == aidex_policy::Action::ModelInvoke && config.runtime_id.is_none(),
        })
    }

    /// Everything the request `id` asks, while a run waits for its answer and
    /// the vault is unlocked. The broker's own record only says who asks for
    /// which tool.
    pub fn request(&self, id: &str) -> Option<ApprovalCard> {
        let held = relock(&self.pending).get(id).cloned()?;
        self.store.get(&held.session).ok()?;
        relock(&held.card).clone()
    }

    /// The run that makes the call `id`, which the broker runs now.
    pub(crate) fn calling_run(&self, id: &EntityId) -> Option<Run> {
        let run = self.calling.run(id)?;
        self.store.run(&run).ok()
    }

    /// A call the conversation makes for itself or its user.
    pub(crate) fn own_call(
        &self,
        s: &SessionDetail,
        tool: &str,
        input: Value,
        origin: Origin,
    ) -> Result<ToolInvocation, String> {
        let workspace = s
            .configuration
            .workspace_id
            .as_deref()
            .ok_or("this needs a selected workspace")?;
        let conversation = Conversation::new(
            autonomy(s.configuration.permission_mode),
            aidex_native_sessions::id("call")?,
            Arc::new(OwnCall(Arc::clone(&self.extensions))),
        );
        Ok(ToolInvocation::new(
            entity(&s.id)?,
            entity(workspace)?,
            ToolId::new(tool).map_err(|e| e.to_string())?,
            input,
            origin,
        )
        .in_conversation(conversation))
    }

    /// Submit the first pending `call` of `run` to the broker: the tool
    /// `resolved` names, else the workspace tool `tool_id`. `Ok(true)` when
    /// the run now waits for an approval.
    pub(crate) fn submit_call(
        self: &Arc<Self>,
        s: &SessionDetail,
        run: &Run,
        call: &ToolCall,
        tool_id: ToolId,
        resolved: Option<Resolved>,
        cancel: &CancelToken,
    ) -> Result<bool, String> {
        let mode = s.configuration.permission_mode;
        let workspace = match (s.configuration.workspace_id.as_deref(), &resolved) {
            (Some(workspace), _) => workspace,
            (None, Some(_)) => NO_WORKSPACE,
            (None, None) => return Err("agent tools require a selected workspace".into()),
        };
        let arguments = serde_json::from_str::<Value>(&call.arguments).ok();
        let input = arguments.clone().map_or(Value::Null, |arguments| {
            resolved
                .as_ref()
                .map_or(arguments.clone(), |resolved| resolved.input(arguments))
        });
        let asks = resolved
            .as_ref()
            .is_some_and(|resolved| resolved.asks(mode));
        let call_id = EntityId::generate("call").map_err(|e| e.to_string())?;
        let held = Arc::new_cyclic(|me| RunCall {
            me: me.clone(),
            engine: Arc::downgrade(self),
            session: s.id.clone(),
            run: run.id.clone(),
            call: call.clone(),
            tool_id: tool_id.clone(),
            call_id: call_id.clone(),
            cancel: cancel.clone(),
            resolved,
            planned: Mutex::default(),
            card: Mutex::default(),
        });
        let conversation = Conversation::new(autonomy(mode), call.id.clone(), held.clone());
        let invocation = ToolInvocation::new(
            entity(&s.id)?,
            entity(workspace)?,
            tool_id,
            input,
            Origin::Agent,
        )
        .with_call_id(call_id.clone())
        .with_cancel(cancel.clone())
        .in_conversation(conversation.asking(asks));
        let result = {
            let _calling = self.calling.enter(&call_id, &run.id);
            match arguments {
                Some(_) => self.broker.submit(invocation),
                None => self
                    .broker
                    .reject(&invocation, "tool arguments are not valid JSON"),
            }
        };
        self.record_result(&held, result)
    }

    /// Run the call the user approved with `approval`.
    pub(crate) fn continue_call(&self, held: &RunCall, approval: &EntityId) -> Result<(), String> {
        let result = {
            let _calling = self.calling.enter(&held.call_id, &held.run);
            self.broker.continue_in_conversation(approval)
        };
        self.record_result(held, result).map(|_| ())
    }

    /// Why the command of `held` was not run on a computer that cannot confine it, for
    /// the user as much as for the model. `None` for a tool that starts no process.
    fn not_confined(&self, held: &RunCall) -> Option<String> {
        let tools = self.broker.tools();
        let tool = tools.iter().find(|tool| tool.id == held.tool_id)?;
        if !tool.risk.spawns_process {
            return None;
        }
        Some(
            if self.runs_in_full_access(held) {
                "This computer cannot confine commands, so this one was not run. Only Full \
                 access runs commands without confining them."
            } else {
                "This computer cannot confine commands, and the settings or rules for this \
                 drive or workspace require it, so this one was not run."
            }
            .into(),
        )
    }

    /// Whether the call would run, with or without asking, if its conversation had Full
    /// access.
    fn runs_in_full_access(&self, held: &RunCall) -> bool {
        let explained = || -> Result<_, String> {
            let mut s = self.store.get(&held.session)?;
            s.configuration.permission_mode = PermissionMode::FullAccess;
            let input = serde_json::from_str(&held.call.arguments).map_err(|e| e.to_string())?;
            let call = self.own_call(&s, held.tool_id.as_str(), input, Origin::Agent)?;
            self.broker.explain(&call).map_err(|e| e.to_string())
        };
        explained().is_ok_and(|explained| {
            !explained.decision.verdict.is_deny() && explained.sandbox_unavailable.is_none()
        })
    }

    /// Store what came of a call in its run. An `Err` ends the run.
    fn record_result(
        &self,
        held: &RunCall,
        result: Result<BrokerOutcome, BrokerError>,
    ) -> Result<bool, String> {
        let extension = held.resolved.is_some();
        let answer = |text: String| {
            self.append_result(&held.run, &held.call.id, text)
                .map(|()| false)
        };
        let ended = |result: &Result<BrokerOutcome, BrokerError>| {
            !matches!(result, Ok(BrokerOutcome::PendingApproval { .. }))
        };
        if extension && held.cancel.is_cancelled() && ended(&result) {
            return Err(RUN_CANCELLED.into());
        }
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(error) => {
                let message = match &error {
                    BrokerError::Approval {
                        refusal: ApprovalRefusal::IntentChanged,
                        ..
                    } => "a file, destination, or other target of the call changed since it was \
                          planned; nothing ran"
                        .into(),
                    other => other.to_string(),
                };
                return if extension {
                    answer(format!("Tool refused: {message}"))
                } else {
                    Err(message)
                };
            }
        };
        match outcome {
            BrokerOutcome::PendingApproval { .. } => Ok(true),
            BrokerOutcome::Completed { output, .. } if extension => {
                let text = output.content["text"].as_str().unwrap_or_default();
                answer(text.to_owned())
            }
            BrokerOutcome::Completed { output, .. } => {
                self.record_output(held, &output).map(|()| false)
            }
            // The run's own doing: it was stopped, or its files cannot be kept.
            BrokerOutcome::Denied { reason, rule, .. } if rule == rules::HOST => Err(reason),
            BrokerOutcome::Denied { reason, rule, .. } if extension => {
                let policy = if of_policy(&rule) {
                    "Policy denied the call: "
                } else {
                    ""
                };
                answer(format!("Tool refused: {policy}{reason}"))
            }
            // Nothing ran and nobody was asked: the model can go on without it.
            BrokerOutcome::Denied { reason, rule, .. } if rule == rules::SANDBOX_UNAVAILABLE => {
                let message = self.not_confined(held).unwrap_or(reason);
                answer(not_started("sandbox_unavailable", &message))
            }
            BrokerOutcome::Denied { reason, rule, .. } if of_policy(&rule) => {
                Err(format!("policy denied: {reason}"))
            }
            BrokerOutcome::Denied { reason, .. } => Err(reason),
            BrokerOutcome::Failed { failure, .. } if extension => {
                let message = crate::untrusted::bounded(&failure.message, MAX_FAILURE_TEXT);
                answer(match failure.stage {
                    FailureStage::Started => format!("Tool failed: {message}"),
                    _ => format!("Tool refused: {message}"),
                })
            }
            BrokerOutcome::Failed {
                failure:
                    ToolFailure {
                        stage: FailureStage::Correctable,
                        reason,
                        message,
                        ..
                    },
                ..
            } => answer(not_started(&reason, &message)),
            BrokerOutcome::Failed { failure, .. } => Err(failure.message),
        }
    }

    /// Store the output of a workspace tool and a checkpoint of every file it
    /// wrote.
    fn record_output(&self, held: &RunCall, output: &ToolOutput) -> Result<(), String> {
        let planned = std::mem::take(&mut *relock(&held.planned));
        let mut checkpoints = Vec::new();
        for (path, before) in planned.before {
            let relative = WorkspacePath::new(&path).map_err(|e| e.to_string())?;
            let absolute = planned
                .root
                .as_ref()
                .ok_or("the call has no workspace")?
                .resolve(&relative, Access::Create)
                .map_err(|e| e.to_string())?;
            checkpoints.push(Checkpoint {
                id: aidex_native_sessions::id("checkpoint")?,
                run_id: held.run.clone(),
                path,
                before,
                after_digest: file_digest(&absolute)?,
            });
        }
        self.store.update(&held.session, |s| {
            s.checkpoints.extend(checkpoints);
            Ok(())
        })?;
        // History holds the output as a model reads it, with diff statistics
        // in place of an applied diff (`crate::tool_view`): any daemon may
        // send stored results to a model as they are, an older one too. The
        // complete output (the applied diff with the file's earlier lines)
        // stays with the run, in encrypted history, for clients.
        let full = serde_json::to_string(output).map_err(|e| e.to_string())?;
        match crate::tool_view::model_tool_result(&full) {
            Some(view) => self.append_output(&held.run, &held.call.id, view, Some(full)),
            None => self.append_result(&held.run, &held.call.id, full),
        }
    }

    /// Record the user's answer to `approval` with the run, which works again.
    /// Refused when the run no longer waits for it.
    fn record_answer(&self, session: &str, approval: &str, approved: bool) -> Result<(), String> {
        self.store.update(session, |s| {
            let asked = s
                .approvals
                .iter_mut()
                .find(|a| a.id == approval)
                .ok_or("approval not found")?;
            if asked.status != "pending" {
                return Err("approval changed or expired".into());
            }
            let run = s
                .runs
                .iter_mut()
                .find(|r| r.id == asked.run_id)
                .ok_or("run not found")?;
            if run.status != RunStatus::WaitingApproval {
                return Err("approval no longer has a waiting run".into());
            }
            asked.status = if approved { "approved" } else { "denied" }.into();
            run.status = RunStatus::Running;
            Ok(())
        })
    }

    /// `record` ended without an answer. The run that waits for it stops: it
    /// is cancelled with the call (an emergency stop, the end of its
    /// session), and otherwise interrupted, so an explicit resume asks again.
    fn request_ended(
        &self,
        session: &str,
        run: &str,
        record: &ApprovalRecord,
    ) -> Result<(), String> {
        let id = record.approval_id.as_str();
        relock(&self.pending).remove(id);
        let waits = |s: &SessionDetail| {
            s.approvals
                .iter()
                .any(|a| a.id == id && a.status == "pending")
        };
        if !waits(&self.store.get(session)?) {
            return Ok(());
        }
        let reason = match &record.state {
            ApprovalState::Cancelled { .. } => return self.cancel(run).map(|_| ()),
            ApprovalState::Revoked { .. } => "The approval request was withdrawn.",
            _ => "The approval request expired before it was answered.",
        };
        self.settle_when(
            run,
            RunStatus::Interrupted,
            Some(format!("{reason} Nothing ran; resume the run to continue.")),
            waits,
        )
        .map(|_| ())
    }

    /// Take back the approvals `ids` that the store settled without an
    /// answer: their calls can never run. Best effort: one that already ended
    /// stays as it is.
    pub(crate) fn withdraw(&self, ids: &[String]) {
        for id in ids {
            relock(&self.pending).remove(id);
            let Ok(id) = EntityId::new(id) else {
                continue;
            };
            let reason = "the run stopped waiting for it";
            if self.broker.in_conversation(&id) && self.broker.cancel_approval(&id, reason).is_err()
            {
                // Approved, but the call has not run.
                let _ = self.broker.revoke_approval(
                    &id,
                    &aidex_broker::Principal::LocalUser,
                    Some(reason),
                );
            }
        }
    }
}
