//! Provider turns and scoped tool exchange; no blind retry of side effects.
use crate::{
    NativeEngine,
    broker::PrepareError,
    engine::{PendingPlan, relock},
    inference::Turn,
    native_tools::{AGENT_ORCHESTRATE, AGENT_RESULT, AGENT_SPAWN},
};
use aidex_core::{CancelToken, EntityId, WorkspacePath};
use aidex_events::{EventKind, Outcome};
use aidex_native_sessions::*;
use aidex_providers::{
    ChatMessage, ChatRequest, ModelId, Role, ToolCallSupport, ToolChoice, ToolSpec,
};
use aidex_tools::PermitIssuer;
use std::sync::Arc;

/// What an approval shows the user and binds to.
pub(crate) struct ApprovalRequest {
    pub pending: PendingPlan,
    pub arguments: serde_json::Value,
    pub fingerprint: String,
    pub preview: Option<serde_json::Value>,
    pub intent_id: EntityId,
}

/// One stored tool result, as [`NativeEngine::tool_output`] reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredToolOutput {
    pub content: String,
    /// `false` when only what a model read of the result is left.
    pub complete: bool,
}

/// Whether `record` holds the whole output of the result message `stored`.
fn records(record: &ToolOutputRecord, stored: &ChatMessage) -> bool {
    Some(&record.call_id) == stored.tool_call_id.as_ref()
        && crate::tool_view::model_tool_result(&record.output).as_deref()
            == Some(stored.content.as_str())
}

/// The record `run` made of the result at `index` of `history`, where its own
/// messages start at `start`, for records that do not name their message.
/// Results with one id and one model view are matched to their records in the
/// order they ran.
fn recorded_by(run: &Run, history: &[ChatMessage], start: usize, index: usize) -> Option<String> {
    let stored = history.get(index)?;
    let before = history
        .get(start..index)?
        .iter()
        .filter(|m| m.tool_call_id == stored.tool_call_id && m.content == stored.content)
        .count();
    run.tool_outputs
        .iter()
        .filter(|record| record.message_index.is_none() && records(record, stored))
        .nth(before)
        .map(|record| record.output.clone())
}

impl NativeEngine {
    pub(crate) fn append_result(&self, id: &str, call: &str, result: String) -> Result<(), String> {
        self.append_output(id, call, result, None)
    }
    /// [`append_result`](Self::append_result) of a result stored as its model
    /// view, with the complete output it was made from (`full`), which goes
    /// to the run's [`Run::tool_outputs`].
    fn append_output(
        &self,
        id: &str,
        call: &str,
        result: String,
        full: Option<String>,
    ) -> Result<(), String> {
        let run = self.store.run(id)?;
        self.store.update(&run.session_id, |s| {
            let r = s
                .runs
                .iter_mut()
                .find(|r| r.id == id)
                .ok_or("run not found")?;
            if r.status == RunStatus::Cancelled {
                return Err("run cancelled".into());
            }
            if let Some(output) = full {
                r.tool_outputs.push(ToolOutputRecord {
                    call_id: call.into(),
                    output,
                    message_index: r.parent_run_id.is_none().then_some(s.messages.len()),
                });
            }
            let message = ChatMessage::tool_result(call, result);
            r.transcript.push(message.clone());
            if !r.pending_calls.is_empty() {
                r.pending_calls.remove(0);
            }
            if r.parent_run_id.is_none() {
                s.messages.push(message);
            }
            Ok(())
        })
    }
    /// The whole result of the call `call_id` in a run's history: for a
    /// workspace tool the output it produced, not the view of it a model
    /// reads.
    ///
    /// The history of a root run is the conversation up to the next root
    /// run's message, so it starts with the runs before it; results the run
    /// got after that message (it was resumed later) belong to it too. The
    /// history of a child run is its own transcript. Providers may repeat call ids, so
    /// `message_index` (the result message's index in that history) says
    /// which result is meant; without it, an id with several results is
    /// refused.
    pub fn tool_output(
        &self,
        run_id: &str,
        call_id: &str,
        message_index: Option<usize>,
    ) -> Result<StoredToolOutput, String> {
        let run = self.store.run(run_id)?;
        let session = self.store.get(&run.session_id)?;
        let (history, end) = if run.parent_run_id.is_none() {
            let end = session
                .runs
                .iter()
                .skip_while(|r| r.id != run.id)
                .skip(1)
                .filter(|r| r.parent_run_id.is_none())
                .find_map(|r| r.message_index)
                .unwrap_or(session.messages.len());
            (&session.messages[..], end)
        } else {
            (&run.transcript[..], run.transcript.len())
        };
        let answers = |index: usize, m: &ChatMessage| {
            let own = || {
                run.tool_outputs
                    .iter()
                    .any(|record| record.message_index == Some(index))
            };
            m.role == Role::Tool
                && m.tool_call_id.as_deref() == Some(call_id)
                && (index < end || own())
        };
        let index = match message_index {
            Some(index) => history
                .get(index)
                .filter(|m| answers(index, m))
                .map(|_| index),
            None => {
                let mut found = history
                    .iter()
                    .enumerate()
                    .filter(|(index, m)| answers(*index, m));
                let first = found.next().map(|(index, _)| index);
                if found.next().is_some() {
                    return Err(
                        "several results have this call id: pass the message_index of one".into(),
                    );
                }
                first
            }
        }
        .ok_or("tool result not found")?;
        let stored = &history[index];
        let full = if run.parent_run_id.is_none() {
            self.recorded_output(&session, index)?
        } else {
            recorded_by(&run, &run.transcript, 0, index)
        };
        Ok(match full {
            Some(content) => StoredToolOutput {
                content,
                complete: true,
            },
            // Every other result is stored as it was produced, unless it is
            // a view whose full record is gone.
            None => StoredToolOutput {
                content: stored.content.clone(),
                complete: !crate::tool_view::is_model_view(&stored.content),
            },
        })
    }
    /// The full record of the result at `index` of a conversation's messages.
    /// A fork copies messages without their runs, so the record of a copied
    /// message is with the conversation it was forked from.
    fn recorded_output(
        &self,
        session: &SessionDetail,
        index: usize,
    ) -> Result<Option<String>, String> {
        // The run that got a result is not always the one whose message came
        // last before it: an older run can be resumed after a newer one.
        let named = session
            .runs
            .iter()
            .filter(|r| r.parent_run_id.is_none())
            .flat_map(|r| &r.tool_outputs)
            .find(|record| {
                record.message_index == Some(index)
                    && session
                        .messages
                        .get(index)
                        .is_some_and(|stored| records(record, stored))
            });
        if let Some(record) = named {
            return Ok(Some(record.output.clone()));
        }
        let owner = session
            .runs
            .iter()
            .filter(|r| r.parent_run_id.is_none())
            .filter_map(|r| Some((r.message_index?, r)))
            .filter(|(start, _)| *start <= index)
            .max_by_key(|(start, _)| *start);
        if let Some((start, run)) = owner {
            return Ok(recorded_by(run, &session.messages, start, index));
        }
        let Some(origin) = session
            .forked_from
            .as_ref()
            .filter(|origin| index < origin.message_count)
        else {
            return Ok(None);
        };
        let source = match self.store.get(&origin.session_id) {
            Ok(source) => source,
            // The source conversation was deleted.
            Err(error) if error.contains("not found") || error.contains("no rows") => {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        let copied = &session.messages[index];
        match source.messages.get(index) {
            Some(m) if m.tool_call_id == copied.tool_call_id && m.content == copied.content => {
                self.recorded_output(&source, index)
            }
            _ => Ok(None),
        }
    }
    /// Park the run until the user decides on `request`.
    ///
    /// The run keeps its live entry until its thread ends, marked no longer
    /// executing before the pause is saved: reconciliation never finds the
    /// running run without an entry, and an approval answered as soon as it
    /// is saved relaunches the run (taking the entry over) instead of finding
    /// it still executing. The plan is held before the approval can be read,
    /// and the pause is saved only for a run that is still running and not
    /// stopped, so a run cancelled or interrupted meanwhile keeps that state
    /// (or, when its stop could not be saved, settles as stopped) and its
    /// plan is dropped.
    fn request_approval(
        &self,
        id: &str,
        run: &Run,
        call: &aidex_providers::ToolCall,
        request: ApprovalRequest,
    ) -> Result<(), String> {
        let approval = Approval {
            id: aidex_native_sessions::id("approval")?,
            run_id: id.into(),
            tool_name: call.name.clone(),
            arguments: request.arguments,
            fingerprint: request.fingerprint,
            status: "pending".into(),
            runtime_id: None,
            runtime_request_id: None,
            runtime_ref: None,
            preview: request.preview,
        };
        relock(&self.pending).insert(approval.id.clone(), request.pending);
        let tokens = relock(&self.live).get_mut(id).map(|live| {
            live.executing = false;
            (live.provider.clone(), live.tool.clone())
        });
        let saved = self.store.update(&run.session_id, |s| {
            let r = s
                .runs
                .iter_mut()
                .find(|r| r.id == id)
                .ok_or("run not found")?;
            // A stop whose state could not be saved (the vault locked and
            // was unlocked again) leaves the run running with its tokens
            // cancelled; it is not paused either.
            let stopped = tokens
                .as_ref()
                .is_some_and(|(provider, tool)| provider.is_stopped() || tool.is_cancelled());
            if r.status != RunStatus::Running || stopped {
                return Err("run stopped before its approval was requested".into());
            }
            r.status = RunStatus::WaitingApproval;
            s.approvals.push(approval.clone());
            Ok(())
        });
        if let Err(error) = saved {
            relock(&self.pending).remove(&approval.id);
            return Err(error);
        }
        self.emit(
            &run.session_id,
            EventKind::ApprovalCreated {
                approval_id: EntityId::new(&approval.id).map_err(|e| e.to_string())?,
                intent_id: request.intent_id,
                summary: "review native tool arguments".into(),
                scope: aidex_events::ApprovalScope::Once,
                expires_at: None,
                stored_call_id: Some(call.id.clone()),
            },
        );
        Ok(())
    }
    /// Handle the first pending call of `run`. `Ok(true)` when the run now
    /// waits for an approval.
    fn handle_call(
        self: &Arc<Self>,
        id: &str,
        run: &Run,
        s: &SessionDetail,
        call: &aidex_providers::ToolCall,
        tool_cancel: &aidex_tools::CancelToken,
    ) -> Result<bool, String> {
        if run.task_graph_id.is_some()
            && (call.name == AGENT_SPAWN
                || call.name == AGENT_RESULT
                || call.name == AGENT_ORCHESTRATE)
        {
            self.append_result(
                id,
                &call.id,
                serde_json::json!({
                    "is_error": true,
                    "code": "tool_unavailable",
                    "message": "child and task graph tools are unavailable in graph tasks",
                    "effect": "not_started"
                })
                .to_string(),
            )?;
            return Ok(false);
        }
        if call.name == AGENT_SPAWN || call.name == AGENT_RESULT || call.name == AGENT_ORCHESTRATE {
            if s.configuration.mode != Mode::Agent {
                return Err("tools are unavailable in chat and plan modes".into());
            }
            if call.name == AGENT_ORCHESTRATE {
                let result =
                    serde_json::from_str::<crate::children::OrchestrateArgs>(&call.arguments)
                        .map_err(|_| "invalid agent_orchestrate arguments".to_string())
                        .and_then(|input| self.create_task_graph(id, &call.id, &input))
                        .and_then(|receipt| {
                            serde_json::to_string(&receipt).map_err(|error| error.to_string())
                        });
                let result = match result {
                    Ok(result) => result,
                    Err(error) => serde_json::json!({
                        "is_error": true,
                        "code": "validation_error",
                        "message": crate::untrusted::bounded(&aidex_events::redact_text(&error), 1024),
                        "effect": "not_started"
                    }).to_string(),
                };
                self.append_result(id, &call.id, result)?;
                return Ok(false);
            }
            let result = if call.name == AGENT_SPAWN {
                let input: crate::children::SpawnArgs =
                    serde_json::from_str(&call.arguments).map_err(|_| "invalid child arguments")?;
                match self.start(
                    &run.session_id,
                    &input.prompt,
                    &format!("child:{}:{}", id, call.id),
                    Some(id.into()),
                ) {
                    Ok(child) => serde_json::json!({"child_run_id":child.id,"status":child.status})
                        .to_string(),
                    Err(error) if error.starts_with(crate::children::CHILD_LIMIT) => {
                        serde_json::json!({
                            "is_error": true,
                            "code": "validation_error",
                            "message": error,
                            "effect": "not_started"
                        })
                        .to_string()
                    }
                    Err(error) => return Err(error),
                }
            } else {
                let input: crate::children::ResultArgs = serde_json::from_str(&call.arguments)
                    .map_err(|_| "invalid child result arguments")?;
                serde_json::to_string(&self.child_result(id, &input.run_id)?)
                    .map_err(|e| e.to_string())?
            };
            self.append_result(id, &call.id, result)?;
            return Ok(false);
        }
        if let Some(resolved) = self.resolve_tool(s, run, &call.name, tool_cancel) {
            let plan = match resolved.and_then(|tool| self.plan_extension(s, run, call, tool)) {
                Ok(plan) => plan,
                Err(refusal) => {
                    self.emit(
                        &run.session_id,
                        EventKind::ToolDenied {
                            call_id: EntityId::generate("call").map_err(|e| e.to_string())?,
                            reason: "native tool refused; details in encrypted run history".into(),
                            stored_call_id: Some(call.id.clone()),
                        },
                    );
                    self.append_result(id, &call.id, format!("Tool refused: {refusal}"))?;
                    return Ok(false);
                }
            };
            self.emit(
                &run.session_id,
                EventKind::ToolRequested {
                    call_id: plan.call_id.clone(),
                    tool_id: EntityId::new(plan.tool.tool_id()).map_err(|e| e.to_string())?,
                    summary: "native tool arguments stored in encrypted history".into(),
                    risk: plan.tool.risk(),
                    stored_call_id: Some(call.id.clone()),
                },
            );
            if plan.needs_approval {
                let request = ApprovalRequest {
                    arguments: plan.input.clone(),
                    fingerprint: plan.fingerprint.clone(),
                    preview: plan.preview.clone(),
                    intent_id: plan.call_id.clone(),
                    pending: PendingPlan::Extension(Box::new(plan)),
                };
                self.request_approval(id, run, call, request)?;
                return Ok(true);
            }
            self.execute_extension(id, call, &plan, tool_cancel)?;
            return Ok(false);
        }
        if s.configuration.mode != Mode::Agent {
            return Err("tools are unavailable in chat and plan modes".into());
        }
        let mut prepared = match self.broker.prepare(s, call) {
            Ok(prepared) => prepared,
            // Nothing started: the model reads why and can correct the call.
            Err(PrepareError::Repairable { code, message }) => {
                let result = serde_json::json!({
                    "is_error": true,
                    "code": code,
                    "message": aidex_events::redact_text(&message),
                    "effect": "not_started",
                });
                self.append_result(id, &call.id, result.to_string())?;
                return Ok(false);
            }
            Err(PrepareError::Fatal(error)) => return Err(error),
        };
        prepared.context.cancel = tool_cancel.clone();
        let call_id = prepared.plan.call_id().clone();
        self.emit(
            &run.session_id,
            EventKind::ToolRequested {
                call_id: call_id.clone(),
                tool_id: prepared.plan.tool_id().entity_id().clone(),
                summary: "native tool arguments stored in encrypted history".into(),
                risk: prepared.plan.risk(),
                stored_call_id: Some(call.id.clone()),
            },
        );
        if prepared.needs_approval {
            let request = ApprovalRequest {
                arguments: prepared.plan.input().clone(),
                fingerprint: prepared.plan.fingerprint().to_string(),
                preview: match &prepared.plan.facts().push {
                    // The call names only a remote; show where it leads.
                    Some(push) => Some(serde_json::json!({
                        "tool": "git.push",
                        "destination": push,
                    })),
                    None => prepared
                        .plan
                        .preview()
                        .map(serde_json::to_value)
                        .transpose()
                        .map_err(|e| e.to_string())?,
                },
                intent_id: call_id,
                pending: PendingPlan::Tool(Box::new(prepared)),
            };
            self.request_approval(id, run, call, request)?;
            return Ok(true);
        }
        self.execute(
            id,
            call,
            &prepared,
            PermitIssuer::Policy {
                rule: "native evaluated policy".into(),
            },
        )?;
        Ok(false)
    }
    pub(crate) fn pump(
        self: &Arc<Self>,
        id: &str,
        cancel: &CancelToken,
        tool_cancel: &aidex_tools::CancelToken,
    ) -> Result<(), String> {
        // A run cancelled, interrupted, or failed before this thread got to
        // it (a launch that raced a cancel) is left as it is.
        if self.transition(id, RunStatus::Running, None)?.status != RunStatus::Running {
            return Ok(());
        }
        loop {
            if cancel.is_cancelled() {
                self.transition(id, RunStatus::Cancelled, None)?;
                return Ok(());
            }
            let run = self.store.run(id)?;
            // Stopped since the last step without this thread's token (a
            // settle that could not reach it): nothing more runs.
            if run.status != RunStatus::Running {
                return Ok(());
            }
            let s = self.store.get(&run.session_id)?;
            if run.steps >= s.configuration.max_steps {
                return Err("native run step budget exhausted".into());
            }
            if let Some(call) = run.pending_calls.first() {
                if !self.reserve_task_step(id)? {
                    self.store.update(&run.session_id, |s| {
                        s.runs
                            .iter_mut()
                            .find(|r| r.id == id)
                            .ok_or("run not found")?
                            .steps += 1;
                        Ok(())
                    })?;
                }
                if self.handle_call(id, &run, &s, call, tool_cancel)? {
                    return Ok(());
                }
                continue;
            }
            if run.steps >= s.configuration.max_steps {
                return Err("native run step budget exhausted".into());
            }
            let primary = self.primary_model(&s.configuration)?;
            let native_tools = primary.1.capabilities.tool_calls == ToolCallSupport::Native;
            let offer = self.offer(&s, &run, native_tools, tool_cancel);
            self.remember_offer(id, &offer);
            let messages = self.assemble(
                &s,
                &run,
                &offer,
                crate::context::instruction_budget(&primary.1),
            )?;
            let start = messages.len().saturating_sub(run.transcript.len());
            let attachments = self.turn_attachments(&s, &run)?;
            let mut request = ChatRequest::new(
                ModelId::new(&s.configuration.model_id).map_err(|e| e.to_string())?,
                messages,
            )
            .with_max_tokens(s.configuration.max_tokens);
            if offer.builtin {
                request.tools = self
                    .broker
                    .tools
                    .specs()
                    .into_iter()
                    .map(|spec| ToolSpec {
                        name: spec.name,
                        description: spec.description,
                        parameters: spec.parameters,
                    })
                    .collect();
                if run.task_graph_id.is_none() {
                    request.tools.push(ToolSpec{name:AGENT_SPAWN.into(),description:"Start a bounded child sharing this workspace and permission mode. Its status never completes the parent.".into(),parameters:serde_json::json!({"type":"object","properties":{"prompt":{"type":"string"}},"required":["prompt"],"additionalProperties":false})});
                    request.tools.push(ToolSpec{name:AGENT_RESULT.into(),description:"Read the persisted status and final result of an immediate child run belonging to this parent. Poll again in a later turn if it is still active.".into(),parameters:serde_json::json!({"type":"object","properties":{"run_id":{"type":"string"}},"required":["run_id"],"additionalProperties":false})});
                    request.tools.push(ToolSpec{name:AGENT_ORCHESTRATE.into(),description:"Persist and execute a bounded task DAG in this native Agent session. Requires exactly one verifier that depends transitively on every worker and reviewer. Task outputs are handed to dependents only as same-session artifacts.".into(),parameters:serde_json::json!({"type":"object","properties":{"max_parallel":{"type":"integer","minimum":1,"maximum":4},"max_steps":{"type":"integer","minimum":1,"maximum":128},"nodes":{"type":"array","minItems":1,"maxItems":4,"items":{"type":"object","properties":{"id":{"type":"string","maxLength":128},"role":{"type":"string","enum":["worker","reviewer","verifier"]},"prompt":{"type":"string","maxLength":16384},"depends_on":{"type":"array","items":{"type":"string","maxLength":128}},"input_artifacts":{"type":"array","items":{"type":"string","maxLength":128}},"step_budget":{"type":"integer","minimum":1}},"required":["id","role","prompt","step_budget"],"additionalProperties":false}}},"required":["max_parallel","max_steps","nodes"],"additionalProperties":false})});
                }
            }
            request.tools.extend(offer.specs());
            if request.tools.is_empty() {
                request.tool_choice = ToolChoice::None;
            }
            let message_index = if self.reserve_task_step(id)? {
                None
            } else {
                self.store.update(&run.session_id, |s| {
                    let r = s
                        .runs
                        .iter_mut()
                        .find(|r| r.id == id)
                        .ok_or("run not found")?;
                    r.steps += 1;
                    if r.parent_run_id.is_none() {
                        let index = s.messages.len();
                        s.messages.push(ChatMessage::assistant(""));
                        Ok(Some(index))
                    } else {
                        Ok(None)
                    }
                })?
            };
            let turn = Turn {
                start,
                nonce: self.run_nonce(&run),
                index: message_index,
                attachments,
                streamed: Default::default(),
            };
            let response = self.infer(&request, &run, &s.configuration, cancel, primary, &turn)?;
            if cancel.is_cancelled() {
                self.transition(id, RunStatus::Cancelled, None)?;
                return Ok(());
            }
            if request.tools.is_empty() && !response.message.tool_calls.is_empty() {
                return Err("provider attempted tools in a non-executing mode".into());
            }
            let calls = response.message.tool_calls.clone();
            self.store.update(&run.session_id, |s| {
                let r = s
                    .runs
                    .iter_mut()
                    .find(|r| r.id == id)
                    .ok_or("run not found")?;
                r.transcript.push(response.message.clone());
                r.pending_calls = calls.clone();
                if let Some(index) = message_index {
                    s.messages[index] = response.message.clone();
                }
                Ok(())
            })?;
            if calls.is_empty() {
                // Children still working are waited for, and results the run
                // has not read are added for one more turn, while a step
                // remains for it. The stored count includes this turn and any
                // retries it reserved.
                self.settle_task_graphs(id, &run.session_id, cancel)?;
                if self.store.run(id)?.steps < s.configuration.max_steps
                    && self.settle_children(id, &run.session_id, cancel)?
                {
                    continue;
                }
                // Announced only when this transition saved the completion: a
                // run cancelled, interrupted, or failed meanwhile keeps that
                // state and is not reported as succeeded.
                let (_, saved) = self.settle(id, RunStatus::Completed, None)?;
                if saved {
                    self.emit(
                        &run.session_id,
                        EventKind::AgentFinished {
                            agent_id: EntityId::new(id).map_err(|e| e.to_string())?,
                            outcome: Outcome::Succeeded,
                        },
                    );
                }
                return Ok(());
            }
        }
    }
    pub(crate) fn execute(
        &self,
        id: &str,
        call: &aidex_providers::ToolCall,
        p: &crate::broker::Prepared,
        issuer: PermitIssuer,
    ) -> Result<(), String> {
        let run = self.store.run(id)?;
        if run.status == RunStatus::Cancelled {
            return Err("run cancelled".into());
        }
        // The registry publishes `tool.started`, `file.changed`,
        // `diff.created`, and `tool.completed` or `tool.failed`, and the
        // launcher `process.*`, all as metadata.
        let output = self
            .broker
            .execute_observed(p, issuer, Arc::clone(&self.events))?;
        let mut checkpoints = vec![];
        for (path, before) in &p.before {
            let relative = WorkspacePath::new(path).map_err(|e| e.to_string())?;
            let absolute = p
                .context
                .root
                .resolve(&relative, aidex_workspace::Access::Create)
                .map_err(|e| e.to_string())?;
            let after_digest = if absolute.exists() {
                digest(&std::fs::read(absolute).map_err(|e| e.to_string())?)
            } else {
                "absent".into()
            };
            checkpoints.push(Checkpoint {
                id: aidex_native_sessions::id("checkpoint")?,
                run_id: id.into(),
                path: path.clone(),
                before: before.clone(),
                after_digest,
            });
        }
        self.store.update(&run.session_id, |s| {
            s.checkpoints.extend(checkpoints);
            Ok(())
        })?;
        // History holds the output as a model reads it, with diff statistics
        // in place of an applied diff (`crate::tool_view`): any daemon may
        // send stored results to a model as they are, an older one too. The
        // complete output (the applied diff with the file's earlier lines)
        // stays with the run, in encrypted history, for clients.
        let full = serde_json::to_string(&output).map_err(|e| e.to_string())?;
        match crate::tool_view::model_tool_result(&full) {
            Some(view) => self.append_output(id, &call.id, view, Some(full)),
            None => self.append_result(id, &call.id, full),
        }
    }
}
