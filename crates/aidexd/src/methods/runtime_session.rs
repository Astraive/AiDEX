//! `runtime.session.*` methods: what a client does with the open session of a
//! conversation's external runtime. The session itself is the engine's
//! (`aidex-harness`); a turn also starts, stops and asks for approvals with the
//! methods every conversation has (`message.send`, `run.cancel`,
//! `approval.respond`).

use crate::{
    errors::{ErrorCode, RpcError},
    methods::{
        native::{SessionParams, native_error, start_error},
        native_view::{self as view, RunView},
        runtime::ensure_session_runtime,
    },
    router::{Router, RouterError},
    rpc::{parse_params, to_result},
    services::Services,
};
use aidex_events::Question;
use aidex_harness::{CompactError, Delivery, EMERGENCY_STOP, RuntimeSessionState};
use aidex_native_sessions::{RuntimeCapabilities, RuntimeError, RuntimeReply};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MessageParams {
    session_id: String,
    content: String,
    command_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompactParams {
    session_id: String,
    /// What the summary has to keep.
    #[serde(default)]
    instructions: String,
    command_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InterruptParams {
    session_id: String,
    /// The run the user sees, so that a late call stops no other one.
    #[serde(default)]
    run_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnswerParams {
    session_id: String,
    request_id: String,
    reply: RuntimeReply,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelParams {
    session_id: String,
    model_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EffortParams {
    session_id: String,
    effort: String,
}

#[derive(Serialize)]
struct OpenQuestions {
    request_id: String,
    questions: Vec<Question>,
}
#[derive(Serialize)]
struct RuntimeSession {
    runtime_id: Option<String>,
    run: Option<RunView>,
    capabilities: RuntimeCapabilities,
    model_id: String,
    effort: Option<String>,
    steering: Vec<String>,
    queued: Vec<String>,
    questions: Vec<OpenQuestions>,
}
impl From<RuntimeSessionState> for RuntimeSession {
    fn from(state: RuntimeSessionState) -> Self {
        let questions = state.questions.into_iter();
        Self {
            runtime_id: state.runtime_id,
            run: state.run.as_ref().map(view::run),
            capabilities: state.capabilities,
            model_id: state.model_id,
            effort: state.effort,
            steering: state.steering,
            queued: state.queued,
            questions: questions
                .map(|open| OpenQuestions {
                    request_id: open.request_id,
                    questions: open.questions,
                })
                .collect(),
        }
    }
}

fn refused(error: RuntimeError) -> RpcError {
    let code = match error.code.as_str() {
        "no_running_turn" | "question_closed" | RuntimeError::DELIVERY_UNKNOWN => {
            ErrorCode::Conflict
        }
        "effort_unsupported" | "model_invalid" => ErrorCode::InvalidArgument,
        EMERGENCY_STOP => ErrorCode::PolicyDenied,
        _ => return super::runtime::error(error),
    };
    RpcError::new(code, error.message).with_data(json!({"reason": error.code}))
}

/// Load the conversation's runtime, if the engine lacks it.
fn prepare(services: &Services, session: &str) -> Result<(), RpcError> {
    let detail = services.native().store().get(session);
    ensure_session_runtime(services, &detail.map_err(native_error)?.configuration)
}

pub(crate) fn register(router: &mut Router, services: &Arc<Services>) -> Result<(), RouterError> {
    let s = services.clone();
    router.register_passive("runtime.session.get", move |_, p| {
        let p: SessionParams = parse_params(p)?;
        let state = s.native().runtime_session(&p.session_id).map_err(refused)?;
        to_result(&RuntimeSession::from(state))
    })?;
    let s = services.clone();
    router.register("runtime.session.commands", move |_, p| {
        let p: SessionParams = parse_params(p)?;
        prepare(&s, &p.session_id)?;
        let commands = s.native().runtime_commands(&p.session_id);
        to_result(&json!({"commands": commands.map_err(refused)?}))
    })?;
    let s = services.clone();
    router.register("runtime.session.send", move |_, p| {
        let p: MessageParams = parse_params(p)?;
        prepare(&s, &p.session_id)?;
        let native = s.native();
        native.has_live_runtime(&p.session_id).map_err(refused)?;
        let run = native
            .start(&p.session_id, &p.content, &p.command_id, None)
            .map_err(start_error)?;
        to_result(&view::run(&run))
    })?;
    for (method, delivery) in [
        ("runtime.session.steer", Delivery::Steer),
        ("runtime.session.queue", Delivery::Queue),
    ] {
        let s = services.clone();
        router.register(method, move |_, p| {
            let p: MessageParams = parse_params(p)?;
            let run = s
                .native()
                .deliver(&p.session_id, &p.content, delivery, &p.command_id)
                .map_err(refused)?;
            to_result(&view::run(&run))
        })?;
    }
    let s = services.clone();
    router.register("runtime.session.compact", move |_, p| {
        let p: CompactParams = parse_params(p)?;
        prepare(&s, &p.session_id)?;
        let started = s
            .native()
            .compact(&p.session_id, &p.instructions, &p.command_id);
        let run = started.map_err(|e| match e {
            CompactError::Runtime(e) => refused(e),
            CompactError::Start(e) => start_error(e),
        })?;
        to_result(&view::run(&run))
    })?;
    let s = services.clone();
    router.register("runtime.session.interrupt", move |_, p| {
        let p: InterruptParams = parse_params(p)?;
        let (run, messages) = s
            .native()
            .interrupt(&p.session_id, p.run_id.as_deref())
            .map_err(refused)?;
        to_result(&json!({"run": view::run(&run), "messages": messages}))
    })?;
    let s = services.clone();
    router.register("runtime.session.answer", move |_, p| {
        let p: AnswerParams = parse_params(p)?;
        let run = s
            .native()
            .answer(&p.session_id, &p.request_id, &p.reply)
            .map_err(refused)?;
        to_result(&view::run(&run))
    })?;
    let s = services.clone();
    router.register("runtime.session.set_model", move |_, p| {
        let p: ModelParams = parse_params(p)?;
        prepare(&s, &p.session_id)?;
        let native = s.native();
        native
            .set_runtime_model(&p.session_id, &p.model_id)
            .map_err(refused)?;
        let state = native.runtime_session(&p.session_id).map_err(refused)?;
        to_result(&RuntimeSession::from(state))
    })?;
    let s = services.clone();
    router.register("runtime.session.set_effort", move |_, p| {
        let p: EffortParams = parse_params(p)?;
        prepare(&s, &p.session_id)?;
        let native = s.native();
        native
            .set_runtime_effort(&p.session_id, &p.effort)
            .map_err(refused)?;
        let state = native.runtime_session(&p.session_id).map_err(refused)?;
        to_result(&RuntimeSession::from(state))
    })?;
    Ok(())
}

#[cfg(test)]
#[path = "runtime_session_tests.rs"]
mod tests;
