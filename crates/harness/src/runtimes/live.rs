//! What a client does with the open session of a conversation's external
//! runtime: messages for the running turn, its end, the answers to its
//! questions, and the model and effort in use.
//!
//! What a turn waits for (messages, questions) is known only while its run is
//! active and is never stored: it ends with the run, also when the daemon ends.
use super::{detail::live_detail, tools::OpenCalls};
use crate::{
    EMERGENCY_STOP, NativeEngine,
    engine::{LiveRun, relock},
};
use aidex_core::EntityId;
use aidex_events::{Question, QuestionStatus};
use aidex_native_sessions::*;
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

/// Most messages of the user that wait for one turn.
const WAITING: usize = 50;
/// Most bytes of them as JSON, all together: a client gets them in one answer.
const WAITING_BYTES: usize = 640 * 1024;
/// Most bytes of such a message, as for one that starts a turn.
const MESSAGE_BYTES: usize = 256 * 1024;
/// How long to wait for a turn that has just started to have its session, and
/// for the run of an interrupted turn to be settled.
const SETTLE: Duration = Duration::from_secs(2);

/// What the running turn of a run has besides its text.
#[derive(Default)]
pub(crate) struct TurnState {
    pub session: Option<SharedRuntimeSession>,
    steering: Vec<String>,
    queued: Vec<String>,
    questions: Vec<OpenQuestions>,
    /// The commands that gave the turn a message: the message's digest, and
    /// what became of it.
    commands: HashMap<String, (String, Given)>,
    pub(super) calls: OpenCalls,
}
/// What became of a message that was given to a runtime.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Given {
    Passing,
    Taken,
    /// The runtime did not say whether it took it.
    Unknown,
}
impl TurnState {
    /// Whether `text` can wait too.
    fn takes(&self, text: &str) -> bool {
        let waiting = || self.steering.iter().chain(&self.queued);
        let bytes = waiting().map(|text| wire_bytes(text)).sum::<usize>();
        waiting().count() < WAITING && bytes.saturating_add(wire_bytes(text)) <= WAITING_BYTES
    }
}
/// The questions of one request that nobody answered yet.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenQuestions {
    pub request_id: String,
    pub questions: Vec<Question>,
}
/// A conversation's external runtime as it is now.
#[derive(Clone, Debug)]
pub struct RuntimeSessionState {
    /// `None` for a conversation the daemon answers itself.
    pub runtime_id: Option<String>,
    /// The active root run.
    pub run: Option<Run>,
    pub capabilities: RuntimeCapabilities,
    pub model_id: String,
    /// The effort in use, or the one the next turn asks for.
    pub effort: Option<String>,
    /// The messages that wait for the running turn, and those that follow it.
    pub steering: Vec<String>,
    pub queued: Vec<String>,
    pub questions: Vec<OpenQuestions>,
}
/// Whether a message joins the running turn at its next step or follows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Steer,
    Queue,
}

/// Why a conversation was not shortened.
#[derive(Debug)]
pub enum CompactError {
    /// The runtime cannot do it.
    Runtime(RuntimeError),
    /// The turn did not start, for a reason of [`NativeEngine::start`].
    Start(String),
}
impl From<RuntimeError> for CompactError {
    fn from(error: RuntimeError) -> Self {
        Self::Runtime(error)
    }
}

fn failure(code: &str, message: &str) -> RuntimeError {
    RuntimeError {
        code: code.into(),
        message: message.into(),
    }
}
fn no_turn() -> RuntimeError {
    failure(NO_RUNNING_TURN, "This conversation has no running turn")
}
/// The bytes `text` takes in an answer.
fn wire_bytes(text: &str) -> usize {
    serde_json::to_string(text).map_or(usize::MAX, |json| json.len())
}
/// An error of the store, whose text can be private to the daemon.
fn store_failure(error: String) -> RuntimeError {
    if error.contains("vault is locked") {
        failure("vault_locked", "Unlock the vault first")
    } else if error.contains("not found") || error.contains("Query returned no rows") {
        failure("not_found", "This conversation does not exist")
    } else {
        failure("state_unavailable", "The conversation could not be read")
    }
}
/// `RuntimeError.code` of what needs a running turn when there is none.
const NO_RUNNING_TURN: &str = "no_running_turn";

/// Whether `reply` answers exactly what was asked.
fn answers(questions: &[Question], reply: &RuntimeReply) -> bool {
    let RuntimeReply::Answers { answers } = reply else {
        return true;
    };
    answers.len() == questions.len()
        && questions.iter().all(|question| {
            let mut given = answers.iter().filter(|answer| answer.id == question.id);
            let (Some(answer), None) = (given.next(), given.next()) else {
                return false;
            };
            let typed = answer.text.as_deref().map_or("", str::trim);
            let offered = answer.selected.iter().enumerate().all(|(at, label)| {
                !answer.selected[..at].contains(label)
                    && question.options.iter().any(|option| option.label == *label)
            });
            offered
                && typed.len() <= MESSAGE_BYTES
                && (question.multiple || answer.selected.len() <= 1)
                && !(answer.selected.is_empty() && typed.is_empty())
        })
}

impl NativeEngine {
    pub(super) fn with_turn<T>(
        &self,
        run: &str,
        change: impl FnOnce(&mut TurnState) -> T,
    ) -> Option<T> {
        relock(&self.live)
            .get_mut(run)
            .map(|live| change(&mut live.turn))
    }
    /// The conversation's active root run.
    fn active_run(&self, session: &str) -> Result<Option<Run>, RuntimeError> {
        let detail = self.store.get(session).map_err(store_failure)?;
        let mut runs = detail.runs.into_iter().rev();
        Ok(runs.find(|run| run.parent_run_id.is_none() && run.status.active()))
    }
    /// The conversation's external runtime.
    fn conversation_runtime(
        &self,
        session: &str,
    ) -> Result<(SessionConfig, Option<Arc<dyn RuntimeExecutor>>), RuntimeError> {
        let config = self
            .store
            .get(session)
            .map_err(store_failure)?
            .configuration;
        let external = config.runtime_id.as_deref().filter(|id| *id != "native");
        let runtime = external.and_then(|id| relock(&self.runtimes).get(id).cloned());
        Ok((config, runtime))
    }
    /// The session that `run`'s turn uses. A run that has just started gets a
    /// moment to have one.
    fn turn_session(&self, run: &str) -> Result<SharedRuntimeSession, RuntimeError> {
        let until = Instant::now() + SETTLE;
        loop {
            let (session, executing) = {
                let live = relock(&self.live);
                let live = live.get(run).ok_or_else(no_turn)?;
                (live.turn.session.clone(), live.executing)
            };
            if let Some(session) = session {
                return Ok(session);
            }
            if !executing || Instant::now() >= until {
                return Err(no_turn());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    /// Open the session of a root run's conversation, or keep to one process
    /// per turn (`None`) for a runtime without open sessions and for a child
    /// run, whose conversation is another's.
    pub(super) fn open_session(
        &self,
        runtime: &dyn RuntimeExecutor,
        request: &RuntimeRequest,
    ) -> Result<Option<SharedRuntimeSession>, RuntimeError> {
        if request.parent_run_id.is_some() || !runtime.capabilities().live_session {
            return Ok(None);
        }
        let id = runtime.descriptor().id;
        let known = relock(&self.sessions).get(&request.session_id).cloned();
        let session = match known {
            Some((runtime, session)) if runtime == id => session,
            _ => match runtime.open_session(request) {
                Ok(session) => session,
                Err(error) if error.is_unsupported() => return Ok(None),
                Err(error) => return Err(error),
            },
        };
        relock(&self.sessions).insert(request.session_id.clone(), (id, session.clone()));
        self.with_turn(&request.run_id, |turn| turn.session = Some(session.clone()));
        Ok(Some(session))
    }
    /// Give `session` the effort the user chose for the conversation. Returns
    /// it when the model does not have it, so the turn runs without.
    pub(super) fn prepare_effort(
        &self,
        session: &dyn LiveRuntimeSession,
        request: &RuntimeRequest,
    ) -> Option<String> {
        if request.operation == RuntimeOperation::Approval {
            return None;
        }
        let effort = self.store.session_meta(&request.session_id).ok()?.effort?;
        // The efforts are those of a model, so the session learns it first.
        let model = request.model.as_deref().unwrap_or(RUNTIME_DEFAULT_MODEL);
        let _ = session.set_model(model);
        session.set_effort(&effort).is_err().then_some(effort)
    }
    /// Forget the open sessions of runtime `id` (`None`: of all), whose
    /// executor is replaced.
    pub(super) fn drop_sessions(&self, id: Option<&str>) {
        relock(&self.sessions).retain(|_, (runtime, _)| id.is_some_and(|id| runtime != id));
    }
    /// Forget the open session of a conversation that was deleted.
    pub fn forget_session(&self, session: &str) {
        relock(&self.sessions).remove(session);
    }

    /// Note what waits for the turn of `run`.
    pub(super) fn note_queue(&self, run: &str, steering: &[String], queued: &[String]) {
        self.with_turn(run, |turn| {
            turn.steering = steering.to_vec();
            turn.queued = queued.to_vec();
        });
    }
    /// Note what became of a question. Returns whether clients learn it: a
    /// question that is not open any more is not closed again.
    pub(super) fn note_question(
        &self,
        run: &str,
        request_id: &str,
        status: QuestionStatus,
        questions: &[Question],
    ) -> bool {
        self.with_turn(run, |turn| {
            let before = turn.questions.len();
            turn.questions.retain(|open| open.request_id != request_id);
            if status == QuestionStatus::Asked {
                turn.questions.push(OpenQuestions {
                    request_id: request_id.into(),
                    questions: questions.to_vec(),
                });
            }
            status == QuestionStatus::Asked || turn.questions.len() < before
        })
        .unwrap_or(false)
    }
    /// Close every question of `run`, which is over: nobody waits for an
    /// answer.
    pub(crate) fn close_questions(&self, session: &str, run: &str) {
        let open = self.with_turn(run, |turn| std::mem::take(&mut turn.questions));
        self.report_closed(session, run, open.unwrap_or_default());
    }
    /// The same for a registry entry that was removed.
    pub(crate) fn close_removed(&self, session: &str, run: &str, live: LiveRun) {
        self.report_closed(session, run, live.turn.questions);
    }
    fn report_closed(&self, session: &str, run: &str, open: Vec<OpenQuestions>) {
        for question in open {
            self.report_question(
                session,
                run,
                &question.request_id,
                QuestionStatus::Cancelled,
            );
        }
    }
    fn report_question(&self, session: &str, run: &str, request_id: &str, status: QuestionStatus) {
        let event = RuntimeEvent::Question {
            request_id: request_id.into(),
            status,
            questions: vec![],
        };
        self.report(session, run, &event);
    }
    /// Tell clients a live detail the runtime does not report itself.
    fn report(&self, session: &str, run: &str, event: &RuntimeEvent) {
        if let Ok(run) = EntityId::new(run)
            && let Ok(Some(event)) = live_detail(&run, event)
        {
            self.emit(session, event);
        }
    }

    /// What clients that did not follow the conversation need to go on with
    /// it.
    pub fn runtime_session(&self, session: &str) -> Result<RuntimeSessionState, RuntimeError> {
        let (config, runtime) = self.conversation_runtime(session)?;
        let run = self.active_run(session)?;
        let open = relock(&self.sessions)
            .get(session)
            .filter(|(id, _)| config.runtime_id.as_ref() == Some(id))
            .map(|(_, session)| session.clone());
        let capabilities = match (&open, &runtime) {
            (Some(open), Some(_)) => open.capabilities(),
            (None, Some(runtime)) => runtime.capabilities(),
            (_, None) => RuntimeCapabilities::default(),
        };
        let chosen = self.store.session_meta(session).map_err(store_failure)?;
        let effort = open.and_then(|open| open.effort()).or(chosen.effort);
        let (steering, queued, questions) = run
            .as_ref()
            .and_then(|run| {
                self.with_turn(&run.id, |turn| {
                    (
                        turn.steering.clone(),
                        turn.queued.clone(),
                        turn.questions.clone(),
                    )
                })
            })
            .unwrap_or_default();
        Ok(RuntimeSessionState {
            runtime_id: config.runtime_id.filter(|id| id != "native"),
            run,
            capabilities,
            model_id: config.model_id,
            effort,
            steering,
            queued,
            questions,
        })
    }
    /// Give the running turn a message. A repeated `command` gives it once.
    /// Refused with [`EMERGENCY_STOP`] while an emergency stop is in effect.
    pub fn deliver(
        &self,
        session: &str,
        text: &str,
        delivery: Delivery,
        command: &str,
    ) -> Result<Run, RuntimeError> {
        if text.trim().is_empty() || text.len() > MESSAGE_BYTES {
            return Err(failure(
                "invalid_request",
                "A message needs text, at most 256 KiB",
            ));
        }
        if command.is_empty() || command.len() > 128 {
            return Err(failure("invalid_request", "A command id is required"));
        }
        self.live_conversation(session)?;
        if let Some(stopped) = self.emergency_stop() {
            return Err(failure(EMERGENCY_STOP, &stopped));
        }
        let run = self.active_run(session)?.ok_or_else(no_turn)?;
        let open = self.turn_session(&run.id)?;
        let digest = digest(format!("{delivery:?}:{text}").as_bytes());
        let begun = self.with_turn(&run.id, |turn| match turn.commands.get(command) {
            Some((same, given)) if *same == digest => match given {
                Given::Taken => Ok(false),
                Given::Passing => Err(failure(
                    "runtime_busy",
                    "This message is being delivered already",
                )),
                // Giving it again could say it twice.
                Given::Unknown => Err(failure(
                    RuntimeError::DELIVERY_UNKNOWN,
                    "The runtime did not say whether it took this message, and it can still do so",
                )),
            },
            Some(_) => Err(failure(
                "conflict",
                "The command id was used for another message",
            )),
            None if !turn.takes(text) => Err(failure(
                "runtime_busy",
                "Too many messages wait for this turn",
            )),
            None => {
                turn.commands
                    .insert(command.into(), (digest, Given::Passing));
                Ok(true)
            }
        });
        if !begun.ok_or_else(no_turn)?? {
            return Ok(run);
        }
        let delivered = match delivery {
            Delivery::Steer => open.steer(text),
            Delivery::Queue => open.queue(text),
        };
        let shown = {
            let mut live = relock(&self.live);
            live.get_mut(&run.id).and_then(|live| {
                let turn = &mut live.turn;
                let unknown = match &delivered {
                    Ok(()) => false,
                    Err(e) if e.code == RuntimeError::DELIVERY_UNKNOWN => true,
                    Err(_) => {
                        turn.commands.remove(command);
                        return None;
                    }
                };
                if let Some((_, given)) = turn.commands.get_mut(command) {
                    *given = if unknown {
                        Given::Unknown
                    } else {
                        Given::Taken
                    };
                }
                if unknown {
                    return None;
                }
                // Nothing reads what the runtime says while the run waits for
                // a decision, so clients learn here that the message waits too.
                (!live.executing).then(|| {
                    match delivery {
                        Delivery::Steer => turn.steering.push(text.into()),
                        Delivery::Queue => turn.queued.push(text.into()),
                    }
                    RuntimeEvent::Queue {
                        steering: turn.steering.clone(),
                        queued: turn.queued.clone(),
                    }
                })
            })
        };
        if let Some(event) = shown {
            self.report(session, &run.id, &event);
        }
        delivered.map(|()| run)
    }
    /// End the running turn, but only that of `run` when one is named, and keep
    /// the session. Returns the run as it ended and the messages it did not take
    /// up.
    pub fn interrupt(
        &self,
        session: &str,
        run: Option<&str>,
    ) -> Result<(Run, Vec<String>), RuntimeError> {
        self.live_conversation(session)?;
        let active = self.active_run(session)?;
        let run = active
            .filter(|active| run.is_none_or(|run| run == active.id))
            .ok_or_else(no_turn)?;
        let left = match self.turn_session(&run.id) {
            Ok(open) => match open.interrupt() {
                Ok(left) => left,
                Err(error) if error.is_unsupported() => return Err(error),
                // It ended by itself, or will be ended below.
                Err(_) => vec![],
            },
            Err(_) => vec![],
        };
        // The thread of the run records how it ended. It is not stopped before
        // that, which would end the session too.
        let until = Instant::now() + SETTLE;
        while relock(&self.live)
            .get(&run.id)
            .is_some_and(|live| live.executing)
            && Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        // Its children, and a run that waited for a decision.
        let run = self.cancel(&run.id).map_err(store_failure)?;
        Ok((run, left))
    }
    /// Answer or dismiss an open question of the running turn.
    pub fn answer(
        &self,
        session: &str,
        request_id: &str,
        reply: &RuntimeReply,
    ) -> Result<Run, RuntimeError> {
        let closed = || {
            failure(
                "question_closed",
                "This question is not open any more, so it takes no answer",
            )
        };
        self.live_conversation(session)?;
        let run = self.active_run(session)?.ok_or_else(closed)?;
        let open = self
            .with_turn(&run.id, |turn| {
                let mut open = turn.questions.iter();
                open.find(|open| open.request_id == request_id).cloned()
            })
            .flatten()
            .ok_or_else(closed)?;
        if !answers(&open.questions, reply) {
            return Err(failure(
                "invalid_request",
                "Every question needs one answer: one of its options, or text",
            ));
        }
        self.turn_session(&run.id)?.respond(request_id, reply)?;
        let status = match reply {
            RuntimeReply::Answers { .. } => QuestionStatus::Answered,
            RuntimeReply::Cancelled {} => QuestionStatus::Cancelled,
        };
        // Unless the runtime said so itself meanwhile.
        if self.note_question(&run.id, request_id, status, &[]) {
            self.report_question(session, &run.id, request_id, status);
        }
        Ok(run)
    }
    /// Use `model` from the next model call on, also in the running turn.
    pub fn set_runtime_model(&self, session: &str, model: &str) -> Result<(), RuntimeError> {
        let mut changed = self.live_conversation(session)?;
        changed.model_id = model.into();
        if changed.validate().is_err() {
            return Err(failure(
                "invalid_request",
                "This is not the name of a model",
            ));
        }
        let open = self.chosen_session(session)?;
        // Saved first: a runtime that can only be asked later says so to the
        // turn, which then puts the model back it has ([`RuntimeEvent::ModelRefused`]).
        let save = |from: Option<&str>, to: &str| {
            let update = self.store.update(session, |detail| {
                let now = &mut detail.configuration.model_id;
                let before = now.clone();
                if from.is_none_or(|from| from == before) {
                    *now = to.into();
                }
                Ok(before)
            });
            update.map_err(store_failure)
        };
        let before = save(None, model)?;
        if let Some(open) = open
            && let Err(refused) = open.set_model(model)
        {
            save(Some(model), &before)?;
            return Err(refused);
        }
        Ok(())
    }
    /// Use `effort`, in the runtime's own words, from the next model call on,
    /// and in the conversation's later turns.
    pub fn set_runtime_effort(&self, session: &str, effort: &str) -> Result<(), RuntimeError> {
        let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
        if effort.is_empty() || effort.len() > 64 || !effort.chars().all(word) {
            return Err(failure(
                "invalid_request",
                "This is not the name of an effort",
            ));
        }
        self.live_conversation(session)?;
        if let Some(open) = self.chosen_session(session)? {
            open.set_effort(effort)?;
        }
        self.store
            .update_session_meta(session, |meta| {
                meta.effort = Some(effort.into());
                Ok(())
            })
            .map_err(store_failure)
    }
    /// The commands a message to the conversation's runtime can start with.
    pub fn runtime_commands(&self, session: &str) -> Result<Vec<RuntimeCommand>, RuntimeError> {
        let config = self.live_conversation(session)?;
        let known = relock(&self.sessions).get(session).cloned();
        if let Some((id, open)) = known
            && config.runtime_id.as_ref() == Some(&id)
        {
            return open.commands();
        }
        let (_, runtime) = self.conversation_runtime(session)?;
        match runtime {
            Some(runtime) if runtime.capabilities().commands => Ok(runtime.commands()),
            _ => Err(RuntimeError::unsupported("listing commands")),
        }
    }
    /// Have the conversation's runtime go on with a summary of it, in a turn of
    /// its own. `keep` says what the summary has to have.
    pub fn compact(
        self: &Arc<Self>,
        session: &str,
        keep: &str,
        command: &str,
    ) -> Result<Run, CompactError> {
        self.live_conversation(session)?;
        if !self.runtime_session(session)?.capabilities.compact {
            return Err(RuntimeError::unsupported("shortening the conversation").into());
        }
        let message = format!("/{COMPACT_COMMAND} {}", keep.trim());
        self.start(session, message.trim_end(), command, None)
            .map_err(CompactError::Start)
    }
    /// Refuse a conversation whose runtime keeps no session open.
    pub fn has_live_runtime(&self, session: &str) -> Result<(), RuntimeError> {
        self.live_conversation(session).map(drop)
    }
    /// The configuration of a conversation whose runtime keeps a session open.
    fn live_conversation(&self, session: &str) -> Result<SessionConfig, RuntimeError> {
        match self.conversation_runtime(session)? {
            (config, Some(runtime)) if runtime.capabilities().live_session => Ok(config),
            (_, Some(_)) => Err(RuntimeError::unsupported("open sessions")),
            (config, None) if config.runtime_id.as_deref().is_none_or(|id| id == "native") => {
                Err(failure(
                    RuntimeError::UNSUPPORTED,
                    "AiDEX answers this conversation itself, without a runtime",
                ))
            }
            _ => Err(failure(
                "runtime_unavailable",
                "The conversation's runtime is not set up",
            )),
        }
    }
    /// The session a choice goes to: that of the running turn, or the one the
    /// last turn left. `None` when no turn ran yet: the next one reads what is
    /// saved.
    fn chosen_session(&self, session: &str) -> Result<Option<SharedRuntimeSession>, RuntimeError> {
        if let Some(run) = self.active_run(session)? {
            return self.turn_session(&run.id).map(Some);
        }
        let known = relock(&self.sessions).get(session).cloned();
        Ok(known.map(|(_, session)| session))
    }
}
