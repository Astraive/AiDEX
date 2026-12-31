//! OMP processes that stay open between the turns of their conversation.
//!
//! A turn has one thread, which alone reads from the process and writes to it.
//! What other threads want of the turn (a message for it, another model, its
//! end) they put into the conversation's inbox, and the thread of the turn
//! sends it on and tells them what OMP answered. Between two turns the process
//! rests in the pool: nothing reads it, and its watcher ends it when it rests
//! too long, or at once when external runtimes have to stop.
use super::protocol::{Rpc, Waiting, model_choice, response};
use crate::{
    runtime::{ExternalRuntime, Live, abandon},
    state::error,
    transport::Transport,
};
use aidex_core::CancelToken;
use aidex_native_sessions::{
    LiveRuntimeSession, RUNTIME_DEFAULT_MODEL, RuntimeCapabilities, RuntimeControl, RuntimeError,
    RuntimeEvent, RuntimeRequest, RuntimeResponse,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
    time::{Duration, Instant},
};

/// Most processes that are open at once. A turn is never refused for it: a
/// process that rests makes room, and one too many does not come to rest.
const OPEN: usize = 3;
/// How long an interrupted turn may take to end by itself before its process
/// is stopped. The user is told that it ended within two seconds.
const INTERRUPT: Duration = Duration::from_millis(1400);
/// How long a turn waits for the last process of its conversation to end.
const CLOSE: Duration = Duration::from_secs(20);
/// How long another thread waits for OMP to take its message.
const ANSWER: Duration = Duration::from_secs(10);
/// When to look again whether a turn that seems over is.
const LOOK: Duration = Duration::from_millis(100);
/// Most messages that wait to be sent on.
const INBOX: usize = 64;

fn no_turn() -> RuntimeError {
    error("no_running_turn", "OMP is not working on a turn now")
}

/// The conversations that have an open process, by runtime and session.
#[derive(Default)]
pub(crate) struct Pool {
    conversations: Mutex<BTreeMap<(String, String), Arc<Conversation>>>,
}
impl Pool {
    pub fn conversation(&self, runtime: &str, session: &str) -> Arc<Conversation> {
        let mut all = self.lock();
        // What is over leaves nothing behind.
        all.retain(|_, c| Arc::strong_count(c) > 1 || c.state().open());
        all.entry((runtime.to_owned(), session.to_owned()))
            .or_default()
            .clone()
    }
    fn lock(&self) -> MutexGuard<'_, BTreeMap<(String, String), Arc<Conversation>>> {
        self.conversations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
    fn all(&self) -> Vec<Arc<Conversation>> {
        self.lock().values().cloned().collect()
    }
    /// How many processes rest.
    pub fn resting(&self) -> usize {
        let resting = |c: &&Arc<Conversation>| c.state().rest.is_some();
        self.all().iter().filter(resting).count()
    }
    /// End the processes that rested longest until no more than `limit` are
    /// open, or none rests.
    fn trim(&self, limit: usize) {
        loop {
            let all = self.all();
            if all.iter().filter(|c| c.state().open()).count() <= limit {
                return;
            }
            let oldest = all
                .iter()
                .filter_map(|c| Some((c.state().rest.as_ref()?.since, c)))
                .min_by_key(|(since, _)| *since);
            let Some((since, conversation)) = oldest else {
                return;
            };
            conversation.close(|rest| rest.since == since);
        }
    }
    /// Make room for one more process.
    pub fn make_room(&self) {
        self.trim(OPEN);
    }
    /// End the resting processes `which` accepts, and return how many.
    pub fn close(&self, which: impl Fn(&Live) -> bool) -> usize {
        let closing: Vec<Closing> = self
            .all()
            .iter()
            .filter_map(|c| c.close(|rest| which(&rest.live)))
            .collect();
        // All trees are stopped at the same time, so a tree that cannot be
        // stopped delays no other, and dropping these does not wait again.
        let resting = closing.iter().filter_map(|closing| closing.rest.as_ref());
        let trees = resting.map(|rest| &*rest.live.transport.process);
        aidex_sandbox::ManagedProcess::kill_trees(trees);
        closing.len()
    }
}

/// A process between two turns.
pub(crate) struct Rest {
    pub live: Live,
    /// The reference the harness continues this conversation with.
    pub reference: Value,
    /// The last turn was interrupted, and this was its message. The harness
    /// sends such a turn again, which this process already has.
    pub interrupted: Option<String>,
    since: Instant,
}
/// A process that rested and ends when this is dropped. Until then the
/// conversation begins no turn, whose process would find its file still open.
pub(crate) struct Closing {
    rest: Option<Rest>,
    conversation: Arc<Conversation>,
}
impl Drop for Closing {
    fn drop(&mut self) {
        if let Some(mut rest) = self.rest.take() {
            abandon(&mut rest.live);
        }
        self.conversation.state().closing = false;
        self.conversation.closed.notify_all();
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    /// No turn.
    #[default]
    Idle,
    /// The process starts, or takes the turn's first message.
    Opening,
    Running,
    /// The turn waits for a decision, and no thread reads the process.
    Paused,
    /// Nothing is taken any more.
    Ending,
}
#[derive(Default)]
struct State {
    phase: Phase,
    run: String,
    cancel: CancelToken,
    inbox: VecDeque<(Command, Option<mpsc::Sender<Reply>>)>,
    rest: Option<Rest>,
    /// A process that rested here is being ended.
    closing: bool,
    /// The model in use, the efforts it knows, and the one in use.
    model: Option<String>,
    efforts: Vec<String>,
    effort: Option<String>,
    /// The effort a later turn starts with.
    wanted: Option<String>,
    /// The messages that wait in OMP while the turn is paused.
    waiting: Vec<String>,
}
impl State {
    fn open(&self) -> bool {
        self.phase != Phase::Idle || self.rest.is_some()
    }
    /// The messages of a turn whose process no thread reads.
    fn unread(&self) -> Vec<String> {
        let inbox = self.inbox.iter().filter_map(|(command, _)| command.text());
        let waiting = self.waiting.iter().cloned();
        waiting.chain(inbox.map(str::to_owned)).collect()
    }
}
#[derive(Clone, Debug)]
enum Command {
    Steer(String),
    Queue(String),
    Model(String),
    Effort(String),
    Interrupt,
}
impl Command {
    /// The message it gives the turn.
    fn text(&self) -> Option<&str> {
        match self {
            Self::Steer(text) | Self::Queue(text) => Some(text),
            _ => None,
        }
    }
    /// What the user reads when OMP refuses it later than it was accepted.
    fn refusal(&self) -> Option<String> {
        match self {
            Self::Steer(text) | Self::Queue(text) => {
                Some(format!("OMP did not take this message: {text}"))
            }
            Self::Model(model) => Some(format!("OMP cannot use the model {model}.")),
            Self::Effort(effort) => Some(format!("OMP cannot use the thinking level {effort}.")),
            Self::Interrupt => None,
        }
    }
}
/// The messages an interrupted turn did not take up; empty for the others.
type Reply = Result<Vec<String>, RuntimeError>;

/// One conversation of a runtime.
#[derive(Default)]
pub(crate) struct Conversation {
    state: Mutex<State>,
    closed: Condvar,
}
impl Conversation {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// End the process that rests here, when `which` accepts it.
    pub fn close(self: &Arc<Self>, which: impl FnOnce(&Rest) -> bool) -> Option<Closing> {
        let mut state = self.state();
        let rest = if state.rest.as_ref().is_some_and(which) {
            state.rest.take()?
        } else {
            return None;
        };
        state.closing = true;
        Some(Closing {
            rest: Some(rest),
            conversation: self.clone(),
        })
    }
    /// The process that rests here, for the turn that has begun.
    pub fn take(&self) -> Option<Rest> {
        self.state().rest.take()
    }
    /// Begin a turn. The conversation has one at a time.
    pub fn begin(self: &Arc<Self>, run: &str, cancel: &CancelToken) -> Result<Turn, RuntimeError> {
        let (mut state, _) = self
            .closed
            .wait_timeout_while(self.state(), CLOSE, |state| state.closing)
            .unwrap_or_else(PoisonError::into_inner);
        if state.phase != Phase::Idle || state.closing {
            return Err(error(
                "runtime_busy",
                "This conversation already has a running turn",
            ));
        }
        state.phase = Phase::Opening;
        state.run = run.to_owned();
        state.cancel = cancel.clone();
        state.inbox.clear();
        state.waiting.clear();
        Ok(Turn {
            conversation: self.clone(),
            sent: vec![],
            next_look: None,
            stop: None,
            refused: VecDeque::new(),
            message: String::new(),
        })
    }
    /// Pass `command` to the turn and wait until OMP took it. A turn that
    /// starts or waits for a decision takes it as soon as it goes on.
    fn pass(&self, command: Command) -> Reply {
        let answer = {
            let mut state = self.state();
            if state.inbox.len() >= INBOX {
                return Err(error("runtime_busy", "Too many messages wait for OMP"));
            }
            match state.phase {
                Phase::Idle | Phase::Ending => return Err(no_turn()),
                Phase::Opening | Phase::Paused => {
                    state.inbox.push_back((command, None));
                    return Ok(vec![]);
                }
                Phase::Running => {
                    let (sender, answer) = mpsc::channel();
                    state.inbox.push_back((command, Some(sender)));
                    answer
                }
            }
        };
        match answer.recv_timeout(ANSWER) {
            Ok(reply) => reply,
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(no_turn()),
            Err(mpsc::RecvTimeoutError::Timeout) => Err(error(
                "runtime_busy",
                "OMP did not answer yet. It may still take the message.",
            )),
        }
    }
}

struct Sent {
    /// The id OMP repeats in its response.
    id: String,
    what: Sending,
}
enum Sending {
    /// For another thread.
    Command(Command, Option<mpsc::Sender<Reply>>),
    /// The efforts of a model that was just selected, for those who wait for
    /// the change.
    Efforts(Option<mpsc::Sender<Reply>>),
    /// The end of the turn, to an OMP that cannot give its messages back.
    Abort,
    /// Whether the turn is over.
    Look,
}
struct Stop {
    deadline: Instant,
    /// Those who wait for the end.
    replies: Vec<mpsc::Sender<Reply>>,
    /// The messages the turn did not take up.
    left: Vec<String>,
}
pub(crate) enum Step {
    Frame(Value),
    /// OMP refused something that was accepted before OMP saw it. The user
    /// reads this about it.
    Refused(String),
    /// The turn is over and takes nothing any more.
    Settled,
}

/// The running turn of a conversation, held by its thread. The turn is over
/// when this is dropped.
pub(crate) struct Turn {
    conversation: Arc<Conversation>,
    sent: Vec<Sent>,
    /// Set once the turn seems over: when to ask OMP, and how long to wait
    /// before asking again. OMP reports the end of later work itself, so
    /// asking is only for the case that it reported it already.
    next_look: Option<(Instant, Duration)>,
    stop: Option<Stop>,
    /// What OMP refused after it was accepted, for the user.
    refused: VecDeque<String>,
    /// The message the turn began with.
    pub message: String,
}
impl Turn {
    pub fn conversation(&self) -> &Arc<Conversation> {
        &self.conversation
    }
    /// The effort the turn should use, if one was chosen.
    pub fn wanted_effort(&self) -> Option<String> {
        self.conversation.state().wanted.clone()
    }
    /// OMP has the turn's first message, or its decision.
    pub fn runs(&self, rpc: &Rpc) {
        let mut state = self.conversation.state();
        state.phase = Phase::Running;
        state.model.clone_from(&rpc.model);
        state.efforts.clone_from(&rpc.efforts);
        state.effort.clone_from(&rpc.effort);
    }
    /// The turn waits for a decision, and nobody reads what OMP answers until
    /// it has one. Returns `false` when the turn was interrupted just before.
    pub fn pauses(&mut self, rpc: &Rpc) -> bool {
        let mut state = self.conversation.state();
        state.phase = Phase::Paused;
        state.waiting = rpc.waiting.all();
        // OMP has these, whether or not it said so.
        for sent in &mut self.sent {
            match &mut sent.what {
                Sending::Command(command, reply) => {
                    if let Some(text) = command.text()
                        && !state.waiting.iter().any(|waits| waits == text)
                    {
                        state.waiting.push(text.to_owned());
                    }
                    answer(reply.take(), Ok(vec![]));
                }
                Sending::Efforts(reply) => answer(reply.take(), Ok(vec![])),
                Sending::Abort | Sending::Look => {}
            }
        }
        let mut replies = vec![];
        for (command, reply) in &mut state.inbox {
            if matches!(command, Command::Interrupt) {
                replies.extend(reply.take());
            } else {
                answer(reply.take(), Ok(vec![]));
            }
        }
        if replies.is_empty() {
            return true;
        }
        self.stop = Some(Stop {
            deadline: Instant::now(),
            replies,
            left: state.unread(),
        });
        false
    }
    pub fn interrupted(&self) -> bool {
        self.stop.is_some()
    }
    /// The turn seems over.
    pub fn settle(&mut self) {
        self.next_look = Some((Instant::now(), LOOK));
    }
    /// Tell those who interrupted the turn that nothing of it runs any more.
    pub fn stopped(&mut self) {
        if let Some(stop) = &mut self.stop {
            for reply in stop.replies.drain(..) {
                let _ = reply.send(Ok(stop.left.clone()));
            }
        }
    }
    /// End the turn and keep its process for the next one.
    pub fn rest(self, live: Live, reference: Value, pool: &Pool) {
        let interrupted = self.interrupted().then(|| self.message.clone());
        self.conversation.state().rest = Some(Rest {
            live,
            reference,
            interrupted,
            since: Instant::now(),
        });
        drop(self);
        pool.trim(OPEN);
    }
    /// The next frame of the turn. Meanwhile what other threads want goes to
    /// OMP, and what OMP answers goes back to them.
    pub fn next(
        &mut self,
        rpc: &mut Rpc,
        t: &mut Transport,
        cancel: &CancelToken,
    ) -> Result<Step, RuntimeError> {
        loop {
            self.forward(rpc, t)?;
            if let Some(refused) = self.refused.pop_front() {
                return Ok(Step::Refused(refused));
            }
            if let Some(stop) = &self.stop
                && Instant::now() >= stop.deadline
            {
                t.stop();
                return Err(error("cancelled", "The turn was interrupted"));
            }
            let Some(frame) = rpc.poll(t, cancel)? else {
                self.look(rpc, t)?;
                thread::sleep(Duration::from_millis(10));
                continue;
            };
            let sent = |sent: &Sent| frame["type"] == "response" && frame["id"] == sent.id;
            match self.sent.iter().position(sent) {
                None => return Ok(Step::Frame(frame)),
                Some(at) => {
                    let sent = self.sent.remove(at);
                    if self.answered(rpc, t, &frame, sent)? {
                        return Ok(Step::Settled);
                    }
                }
            }
        }
    }
    fn send(
        &mut self,
        rpc: &mut Rpc,
        t: &Transport,
        command: &str,
        params: Value,
        what: Sending,
    ) -> Result<(), RuntimeError> {
        let id = rpc.send(t, command, params)?;
        self.sent.push(Sent { id, what });
        Ok(())
    }
    fn forward(&mut self, rpc: &mut Rpc, t: &Transport) -> Result<(), RuntimeError> {
        loop {
            let Some((command, reply)) = self.conversation.state().inbox.pop_front() else {
                return Ok(());
            };
            if matches!(command, Command::Interrupt) {
                let first = self.stop.is_none();
                let stop = self.stop.get_or_insert_with(|| Stop {
                    deadline: Instant::now() + INTERRUPT,
                    replies: vec![],
                    left: rpc.waiting.all(),
                });
                stop.replies.extend(reply);
                if first {
                    // The messages that wait then are not taken up.
                    rpc.stopping = true;
                    let what = Sending::Command(command, None);
                    self.send(rpc, t, "abort_and_restore_queue", json!({}), what)?;
                }
                continue;
            }
            if self.stop.is_some() {
                answer(reply, Err(no_turn()));
                continue;
            }
            let (name, params) = match &command {
                Command::Steer(text) => ("steer", json!({"message":text})),
                Command::Queue(text) => ("follow_up", json!({"message":text})),
                Command::Effort(effort) => ("set_thinking_level", json!({"level":effort})),
                Command::Model(model) => match model_choice(model) {
                    Ok(params) => ("set_model", params),
                    Err(e) => {
                        self.refuse(&command, reply, e);
                        continue;
                    }
                },
                Command::Interrupt => unreachable!(),
            };
            self.send(rpc, t, name, params, Sending::Command(command, reply))?;
        }
    }
    /// Take OMP's response to what was sent. Returns whether the turn is over.
    fn answered(
        &mut self,
        rpc: &mut Rpc,
        t: &Transport,
        frame: &Value,
        sent: Sent,
    ) -> Result<bool, RuntimeError> {
        let result = response(frame, &sent.id).unwrap_or_else(|| Ok(json!({})));
        match sent.what {
            Sending::Look => return Ok(self.over(&result?)),
            Sending::Abort => {}
            Sending::Efforts(reply) => {
                rpc.efforts = result.map(|data| levels(&data)).unwrap_or_default();
                self.conversation.state().efforts.clone_from(&rpc.efforts);
                answer(reply, Ok(vec![]));
            }
            Sending::Command(Command::Interrupt, _) => match result {
                Ok(data) => {
                    let left = Waiting::withdrawn(&data);
                    if let Some(stop) = &mut self.stop {
                        stop.left = left;
                    }
                    self.settle();
                }
                // An OMP that cannot give the messages back.
                Err(_) => {
                    self.send(rpc, t, "abort", json!({}), Sending::Abort)?;
                    self.settle();
                }
            },
            Sending::Command(command, reply) => {
                if let Err(e) = result {
                    self.refuse(&command, reply, e);
                    return Ok(false);
                }
                match command {
                    Command::Model(model) => {
                        self.conversation.state().model = Some(model.clone());
                        rpc.model = Some(model);
                        let efforts = "get_available_thinking_levels";
                        self.send(rpc, t, efforts, json!({}), Sending::Efforts(reply))?;
                        return Ok(false);
                    }
                    Command::Effort(effort) => {
                        rpc.effort = Some(effort.clone());
                        let mut state = self.conversation.state();
                        state.effort = Some(effort.clone());
                        state.wanted = Some(effort);
                    }
                    _ => {}
                }
                answer(reply, Ok(vec![]));
            }
        }
        Ok(false)
    }
    /// Tell whoever gave `command` that OMP does not take it: the thread that
    /// waits for the answer, or else the user.
    fn refuse(&mut self, command: &Command, reply: Option<mpsc::Sender<Reply>>, e: RuntimeError) {
        match reply {
            Some(reply) => answer(Some(reply), Err(e)),
            None => self.refused.extend(command.refusal()),
        }
    }
    fn look(&mut self, rpc: &mut Rpc, t: &Transport) -> Result<(), RuntimeError> {
        if self.sent.is_empty()
            && let Some((at, wait)) = self.next_look
            && Instant::now() >= at
        {
            self.next_look = Some((Instant::now() + wait, wait * 2));
            self.send(rpc, t, "get_state", json!({}), Sending::Look)?;
        }
        Ok(())
    }
    /// Whether `state` says that nothing runs or waits in OMP, and nobody has
    /// anything more for this turn. It then takes nothing more.
    fn over(&self, state: &Value) -> bool {
        // OMP got this after it was asked how things are, and a message among
        // it is about to start more work.
        if !self.sent.is_empty() {
            return false;
        }
        let waits = !Waiting::of(&state["queuedMessages"]).all().is_empty();
        if state["isSettled"] == false || state["isStreaming"] == true || waits {
            return false;
        }
        let mut state = self.conversation.state();
        if state.inbox.is_empty() {
            state.phase = Phase::Ending;
        }
        state.inbox.is_empty()
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        self.stopped();
        let mut state = self.conversation.state();
        state.phase = Phase::Idle;
        // Those who wait for an answer learn that there is no turn.
        state.inbox.clear();
    }
}
fn answer(reply: Option<mpsc::Sender<Reply>>, result: Reply) {
    if let Some(reply) = reply {
        let _ = reply.send(result);
    }
}
/// The efforts in OMP's answer, lowest first.
pub(super) fn levels(data: &Value) -> Vec<String> {
    let levels = data["levels"].as_array().into_iter().flatten();
    levels
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// One conversation of `runtime` that stays open.
pub(crate) struct OpenSession {
    runtime: ExternalRuntime,
    session: String,
    conversation: Arc<Conversation>,
}
/// What every open session of OMP can do.
pub(crate) fn capabilities() -> RuntimeCapabilities {
    RuntimeCapabilities {
        live_session: true,
        steer: true,
        queue: true,
        interrupt: true,
        set_model: true,
        ..Default::default()
    }
}
impl OpenSession {
    pub fn new(runtime: ExternalRuntime, session: &str) -> Self {
        let conversation = runtime.sessions.conversation(&runtime.config.id, session);
        Self {
            runtime,
            session: session.to_owned(),
            conversation,
        }
    }
    /// Stop a turn no thread reads the process of. `None` when one does.
    fn stop_unread(&self) -> Option<Vec<String>> {
        let state = self.conversation.state();
        match state.phase {
            Phase::Opening => {
                state.cancel.cancel();
                Some(state.unread())
            }
            Phase::Paused => {
                let (run, left) = (state.run.clone(), state.unread());
                drop(state);
                self.runtime.release_run(&run);
                Some(left)
            }
            _ => None,
        }
    }
}
impl LiveRuntimeSession for OpenSession {
    fn capabilities(&self) -> RuntimeCapabilities {
        RuntimeCapabilities {
            efforts: self.conversation.state().efforts.clone(),
            ..capabilities()
        }
    }
    fn effort(&self) -> Option<String> {
        let state = self.conversation.state();
        state.effort.clone().or_else(|| state.wanted.clone())
    }
    fn send(
        &self,
        request: &RuntimeRequest,
        on_event: &mut dyn FnMut(&RuntimeEvent) -> RuntimeControl,
        cancel: &CancelToken,
    ) -> Result<RuntimeResponse, RuntimeError> {
        if request.session_id != self.session {
            return Err(error(
                "invalid_request",
                "The request belongs to another conversation",
            ));
        }
        self.runtime
            .run(request, on_event, cancel, Some(&self.conversation))
    }
    fn steer(&self, text: &str) -> Result<(), RuntimeError> {
        self.conversation
            .pass(Command::Steer(text.to_owned()))
            .map(drop)
    }
    fn queue(&self, text: &str) -> Result<(), RuntimeError> {
        self.conversation
            .pass(Command::Queue(text.to_owned()))
            .map(drop)
    }
    fn interrupt(&self) -> Result<Vec<String>, RuntimeError> {
        match self.stop_unread() {
            Some(left) => Ok(left),
            None => self.conversation.pass(Command::Interrupt),
        }
    }
    /// Between two turns the next request names its model, and what is known
    /// of another one's efforts does not count for it.
    fn set_model(&self, model: &str) -> Result<(), RuntimeError> {
        let chosen = (model != RUNTIME_DEFAULT_MODEL).then_some(model);
        chosen.map(model_choice).transpose()?;
        {
            let mut state = self.conversation.state();
            if matches!(state.phase, Phase::Idle | Phase::Ending) {
                if state.model.as_deref() != chosen {
                    state.model = chosen.map(str::to_owned);
                    state.efforts.clear();
                    state.effort = None;
                }
                return Ok(());
            }
        }
        if chosen.is_none() {
            return Err(error(
                "model_invalid",
                "OMP can go back to its own model only between two turns",
            ));
        }
        self.conversation
            .pass(Command::Model(model.to_owned()))
            .map(drop)
    }
    fn set_effort(&self, effort: &str) -> Result<(), RuntimeError> {
        {
            let mut state = self.conversation.state();
            if !state.efforts.is_empty() && !state.efforts.iter().any(|known| known == effort) {
                return Err(error(
                    "effort_unsupported",
                    "The selected model does not have this thinking level",
                ));
            }
            if !matches!(state.phase, Phase::Running | Phase::Paused) {
                state.wanted = Some(effort.to_owned());
                state.effort = None;
            }
            if matches!(state.phase, Phase::Idle | Phase::Ending) {
                return Ok(());
            }
        }
        self.conversation
            .pass(Command::Effort(effort.to_owned()))
            .map(drop)
    }
    fn close(&self) -> Result<(), RuntimeError> {
        if self.stop_unread().is_none() {
            let state = self.conversation.state();
            if state.phase == Phase::Running {
                state.cancel.cancel();
            }
        }
        self.conversation.close(|_| true);
        Ok(())
    }
}
