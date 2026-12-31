//! OMP processes that stay open between the turns of their conversation.
//!
//! A turn has one thread, which alone reads from the process and writes to it.
//! What other threads want of the turn (a message for it, another model, its
//! end) they put into the conversation's inbox, and the thread of the turn
//! sends it on and tells them what OMP answered. Between two turns the process
//! rests in the pool: nothing reads it, and its watcher ends it when it rests
//! too long, or at once when external runtimes have to stop.
use super::{
    commands, images,
    protocol::{Rpc, Waiting, dismissal, model_choice, not_known, response},
    questions::Dialog,
};
use crate::{
    runtime::{ExternalRuntime, Live, abandon},
    state::error,
    transport::Transport,
};
use aidex_core::CancelToken;
use aidex_events::{NoticeLevel, QuestionStatus};
use aidex_native_sessions::{
    LiveRuntimeSession, RUNTIME_DEFAULT_MODEL, RuntimeCapabilities, RuntimeCommand, RuntimeControl,
    RuntimeError, RuntimeEvent, RuntimeReply, RuntimeRequest, RuntimeResponse,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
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
/// What OMP calls the commands of a turn it may not know in another version.
const STEER: &str = "steer";
const QUEUE: &str = "follow_up";
const MODEL: &str = "set_model";
const EFFORT: &str = "set_thinking_level";
/// When to look again whether a turn that seems over is.
const LOOK: Duration = Duration::from_millis(100);
/// Most messages that wait to be sent on.
const INBOX: usize = 64;

fn no_turn() -> RuntimeError {
    error("no_running_turn", "OMP is not working on a turn now")
}
fn question_closed() -> RuntimeError {
    error("question_closed", "This question is not open any more")
}
fn unanswered() -> RuntimeError {
    error("runtime_busy", "OMP has not answered yet. Try again.")
}
fn warning(message: String) -> RuntimeEvent {
    RuntimeEvent::Notice {
        level: NoticeLevel::Warning,
        message,
        source: None,
    }
}

/// The conversations that have an open process, by runtime and session.
#[derive(Default)]
pub(crate) struct Pool {
    conversations: Mutex<BTreeMap<(String, String), Arc<Conversation>>>,
    /// The commands each runtime has everywhere, for a conversation of it that
    /// had no turn yet.
    commands: Mutex<BTreeMap<String, Vec<RuntimeCommand>>>,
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
    fn known(&self) -> MutexGuard<'_, BTreeMap<String, Vec<RuntimeCommand>>> {
        self.commands.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// The commands `runtime` has everywhere, as far as they are known.
    pub fn commands(&self, runtime: &str) -> Vec<RuntimeCommand> {
        self.known().get(runtime).cloned().unwrap_or_default()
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
        // Every tree is told to stop first, so the waits below overlap.
        for closing in &closing {
            if let Some(rest) = &closing.rest {
                let _ = rest.live.transport.process.kill_tree();
            }
        }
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
    /// Whether that model reads images; `None` while it is not known.
    reads_images: Option<bool>,
    /// The commands of its last process; `None` before one said so.
    commands: Option<Vec<RuntimeCommand>>,
    /// The RPC commands its last process did not know.
    unknown: BTreeSet<&'static str>,
    /// The questions that wait for an answer.
    dialogs: Vec<Dialog>,
    /// The effort a later turn starts with.
    wanted: Option<String>,
    /// The messages that wait in OMP while the turn is paused.
    waiting: Vec<String>,
}
impl State {
    /// Refuse what the last process did not know. The next one is asked again.
    fn knows(&self, command: &str) -> Result<(), RuntimeError> {
        if self.unknown.contains(command) {
            return Err(not_known());
        }
        Ok(())
    }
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
    /// The answer to a dialog, which ends the turn when it dismisses a question
    /// of the agent.
    Answer {
        frame: Value,
        ends_turn: bool,
    },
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
    /// What OMP calls it.
    fn name(&self) -> &'static str {
        match self {
            Self::Steer(_) => STEER,
            Self::Queue(_) => QUEUE,
            Self::Model(_) => MODEL,
            Self::Effort(_) => EFFORT,
            Self::Answer { .. } => "extension_ui_response",
            Self::Interrupt => "abort_and_restore_queue",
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
            Self::Answer { .. } | Self::Interrupt => None,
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
    /// End the process that rests here and keep the next turn waiting until
    /// the result is dropped, so that nobody writes to the saved conversation.
    pub fn hold(self: &Arc<Self>) -> Result<Closing, RuntimeError> {
        let mut state = self.state();
        if state.phase != Phase::Idle || state.closing {
            return Err(error(
                "runtime_busy",
                "This conversation already has a running turn",
            ));
        }
        state.closing = true;
        let mut held = Closing {
            rest: state.rest.take(),
            conversation: self.clone(),
        };
        drop(state);
        if let Some(mut rest) = held.rest.take() {
            abandon(&mut rest.live);
        }
        Ok(held)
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
        state.dialogs.clear();
        Ok(Turn {
            conversation: self.clone(),
            sent: vec![],
            held: vec![],
            next_look: None,
            was_quiet: false,
            stop: None,
            given_up: false,
            ended: false,
            events: vec![],
            message: String::new(),
        })
    }
    /// Pass `command` to the turn and wait until OMP took it. A turn that
    /// starts or waits for a decision takes it as soon as it goes on.
    fn pass(&self, command: Command) -> Reply {
        let late = match command.text() {
            Some(_) => error(
                RuntimeError::DELIVERY_UNKNOWN,
                "OMP has not answered yet and may still take this message",
            ),
            None => unanswered(),
        };
        let answer = {
            let mut state = self.state();
            state.knows(command.name())?;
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
            // It can have come just now. Later ones reach the user another way.
            Err(mpsc::RecvTimeoutError::Timeout) => answer.try_recv().unwrap_or(Err(late)),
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
    /// What no frame reports, for the user.
    Events(Vec<RuntimeEvent>),
    /// The turn is over and takes nothing any more.
    Settled,
}

/// The running turn of a conversation, held by its thread. The turn is over
/// when this is dropped.
pub(crate) struct Turn {
    conversation: Arc<Conversation>,
    sent: Vec<Sent>,
    /// The messages that came while OMP works on a command. It would say nothing
    /// about them then, so they are sent once it is done.
    held: Vec<Command>,
    /// Set once the turn seems over: when to ask OMP, and how long to wait
    /// before asking again. OMP reports the end of later work itself, so
    /// asking is only for the case that it reported it already.
    next_look: Option<(Instant, Duration)>,
    /// OMP did nothing when it was last asked, but owes what a command prints.
    was_quiet: bool,
    stop: Option<Stop>,
    /// A question of the agent was dismissed, so OMP stops the turn.
    given_up: bool,
    /// It did.
    ended: bool,
    /// What the user learns next.
    events: Vec<RuntimeEvent>,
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
    /// OMP has `message`, which begins the turn.
    pub fn begins(&mut self, rpc: &Rpc, message: String) {
        if rpc.unrun {
            self.events.push(warning(format!(
                "OMP first had to read what it missed of this conversation, so it took {message} \
                 for a text and not for a command. Send it again to run it."
            )));
        }
        if let Some(effort) = &rpc.lacks {
            self.events.push(warning(format!(
                "The selected model has no thinking level \"{effort}\", so it uses its own."
            )));
            // From now on its levels are known, and it is not chosen again.
            let mut state = self.conversation.state();
            state.wanted.take_if(|wanted| wanted == effort);
        }
        if rpc.images_left_out {
            self.events.push(warning(
                "The selected model cannot read images, so it did not get those of earlier \
                 messages."
                    .into(),
            ));
        }
        self.message = message;
        self.runs(rpc);
    }
    /// OMP has the turn's first message, or its decision.
    pub fn runs(&self, rpc: &Rpc) {
        let mut state = self.conversation.state();
        state.phase = Phase::Running;
        state.model.clone_from(&rpc.model);
        state.efforts.clone_from(&rpc.efforts);
        state.effort.clone_from(&rpc.effort);
        state.reads_images = rpc.reads_images;
        state.commands.clone_from(&rpc.commands);
        state.unknown.clone_from(&rpc.unknown);
    }
    /// Learn what OMP changed by itself. What it does not know is kept.
    fn learn(&self, rpc: &Rpc) {
        let mut state = self.conversation.state();
        if state.effort != rpc.effort {
            state.effort.clone_from(&rpc.effort);
        }
        if state.model != rpc.model {
            state.model.clone_from(&rpc.model);
        }
        state.reads_images = rpc.reads_images;
        if state.commands != rpc.commands {
            state.commands.clone_from(&rpc.commands);
        }
        if state.unknown != rpc.unknown {
            state.unknown.clone_from(&rpc.unknown);
        }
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
    /// Whether a person ended the turn, by stopping it or by not answering.
    pub fn interrupted(&self) -> bool {
        self.stop.is_some() || self.ended
    }
    /// Whether `frame` says that OMP stopped, because its question was
    /// dismissed. What still waits is taken back then, as for a turn that is
    /// interrupted.
    pub fn gave_up(&mut self, frame: &Value) -> bool {
        if !self.given_up || frame["type"] != "prompt_result" || frame["status"] != "aborted" {
            return false;
        }
        self.ended = true;
        let mut state = self.conversation.state();
        state.inbox.push_back((Command::Interrupt, None));
        true
    }
    /// Show the dialog in `frame`, if it is one, to the person, or close it when
    /// nobody could answer it. Returns whether nothing else is to be done.
    pub fn dialog(&mut self, t: &Transport, frame: &Value) -> Result<bool, RuntimeError> {
        if frame["type"] != "extension_ui_request" {
            return Ok(false);
        }
        if frame["method"] == "cancel" {
            let mut state = self.conversation.state();
            let withdrawn = |dialog: &Dialog| frame["targetId"] == dialog.id;
            if let Some(at) = state.dialogs.iter().position(withdrawn) {
                let request_id = state.dialogs.remove(at).id;
                self.events.push(RuntimeEvent::Question {
                    request_id,
                    status: QuestionStatus::Cancelled,
                    questions: vec![],
                });
            }
            return Ok(true);
        }
        let Some(dismissal) = dismissal(frame) else {
            return Ok(false);
        };
        if self.interrupted() || self.given_up {
            t.send(dismissal)?;
            return Ok(true);
        }
        let Some(dialog) = Dialog::read(frame) else {
            t.send(dismissal)?;
            self.events.push(warning(
                "OMP asked something AiDEX cannot show, so it got no answer.".into(),
            ));
            return Ok(true);
        };
        self.events.push(RuntimeEvent::Question {
            request_id: dialog.id.clone(),
            status: QuestionStatus::Asked,
            questions: dialog.questions.clone(),
        });
        let mut state = self.conversation.state();
        state.dialogs.retain(|open| open.id != dialog.id);
        state.dialogs.push(dialog);
        Ok(true)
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
            self.events.extend(rpc.details.due());
            if !self.events.is_empty() {
                return Ok(Step::Events(std::mem::take(&mut self.events)));
            }
            if let Some(stop) = &self.stop
                && Instant::now() >= stop.deadline
            {
                t.stop();
                return Err(error("cancelled", "The turn was interrupted"));
            }
            let frame = rpc.poll(t, cancel).map_err(|e| self.unanswered(e))?;
            let Some(frame) = frame else {
                self.look(rpc, t)?;
                thread::sleep(Duration::from_millis(10));
                continue;
            };
            self.learn(rpc);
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
    /// `e`, or what it means when a person was asked meanwhile.
    fn unanswered(&self, e: RuntimeError) -> RuntimeError {
        if e.code != "idle_timeout" || self.conversation.state().dialogs.is_empty() {
            return e;
        }
        error(
            "idle_timeout",
            "OMP asked a question that nobody answered in time, so it was stopped",
        )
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
        if self.stop.is_none() && !rpc.owes_output() && !self.held.is_empty() {
            let held = self.held.drain(..).map(|command| (command, None));
            let mut state = self.conversation.state();
            let later = std::mem::take(&mut state.inbox);
            state.inbox = held.chain(later).collect();
        }
        loop {
            let Some((command, reply)) = self.conversation.state().inbox.pop_front() else {
                return Ok(());
            };
            if matches!(command, Command::Interrupt) {
                let first = self.stop.is_none();
                let stop = self.stop.get_or_insert_with(|| Stop {
                    deadline: Instant::now() + INTERRUPT,
                    replies: vec![],
                    left: [rpc.waiting.all(), texts(&self.held)].concat(),
                });
                stop.replies.extend(reply);
                if first {
                    // The messages that wait then are not taken up.
                    rpc.stopping = true;
                    let name = command.name();
                    let what = Sending::Command(command, None);
                    self.send(rpc, t, name, json!({}), what)?;
                }
                continue;
            }
            if self.stop.is_some() {
                answer(reply, Err(no_turn()));
                continue;
            }
            if rpc.owes_output() && command.text().is_some() {
                self.hold(command);
                answer(reply, Ok(vec![]));
                continue;
            }
            let params = match &command {
                Command::Steer(text) | Command::Queue(text) => json!({"message":text}),
                Command::Effort(effort) => json!({"level":effort}),
                Command::Model(model) => match model_choice(model) {
                    Ok(params) => params,
                    Err(e) => {
                        self.refuse(rpc, &command, reply, e);
                        continue;
                    }
                },
                Command::Answer { frame, ends_turn } => {
                    self.given_up |= ends_turn;
                    // OMP does not confirm it.
                    t.send(frame.clone())?;
                    continue;
                }
                Command::Interrupt => unreachable!(),
            };
            let name = command.name();
            self.send(rpc, t, name, params, Sending::Command(command, reply))?;
        }
    }
    /// Keep a message for later, those that steer before the others, and show
    /// that it waits.
    fn hold(&mut self, command: Command) {
        let steers = |held: &Command| matches!(held, Command::Steer(_));
        let queued = self.held.iter().position(|held| !steers(held));
        let at = queued.filter(|_| steers(&command));
        self.held.insert(at.unwrap_or(self.held.len()), command);
        let (steering, queued): (Vec<_>, Vec<_>) = self.held.iter().cloned().partition(steers);
        let waiting = Waiting {
            steering: texts(&steering),
            queued: texts(&queued),
        };
        self.events.push(waiting.event());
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
            Sending::Look => return Ok(self.over(rpc, &result?)),
            Sending::Abort => {}
            Sending::Efforts(reply) => {
                rpc.efforts = result.map(|data| levels(&data)).unwrap_or_default();
                self.conversation.state().efforts.clone_from(&rpc.efforts);
                answer(reply, Ok(vec![]));
            }
            Sending::Command(Command::Interrupt, _) => match result {
                Ok(data) => {
                    let left = [Waiting::withdrawn(&data), texts(&self.held)].concat();
                    if let Some(stop) = &mut self.stop {
                        if stop.replies.is_empty() {
                            // Nobody asked for the end, so nobody gets them back.
                            let texts = left.iter().cloned().map(Command::Queue);
                            let lost = texts.filter_map(|lost| lost.refusal());
                            self.events.extend(lost.map(warning));
                        }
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
                let (window, reads_images) = match result {
                    Ok(data) => (data["contextWindow"].as_u64(), images::read_by(&data)),
                    Err(e) => {
                        if e.is_unsupported() {
                            rpc.unknown.insert(command.name());
                            self.learn(rpc);
                        }
                        self.refuse(rpc, &command, reply, e);
                        return Ok(false);
                    }
                };
                match command {
                    Command::Model(model) => {
                        self.conversation.state().model = Some(model.clone());
                        rpc.begun_with = Some(model.clone());
                        if let Some(window) = window {
                            rpc.details.window = Some(window);
                        }
                        rpc.model = Some(model);
                        rpc.reads_images = reads_images;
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
    /// still waits for the answer, or else the user.
    fn refuse(
        &mut self,
        rpc: &Rpc,
        command: &Command,
        reply: Option<mpsc::Sender<Reply>>,
        e: RuntimeError,
    ) {
        if reply.is_some_and(|reply| reply.send(Err(e)).is_ok()) {
            return;
        }
        if let Command::Model(model) = command {
            self.events.push(RuntimeEvent::ModelRefused {
                model: model.clone(),
                using: rpc.model.clone(),
            });
        }
        if let Some(refusal) = command.refusal() {
            self.events.push(warning(refusal));
            // Clients may list it among the messages that wait.
            self.events.push(rpc.waiting.event());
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
    fn over(&mut self, rpc: &mut Rpc, state: &Value) -> bool {
        // OMP got this after it was asked how things are, and a message among
        // it is about to start more work.
        if !self.sent.is_empty() {
            return false;
        }
        let waits = !Waiting::of(&state["queuedMessages"]).all().is_empty();
        if state["isSettled"] == false || state["isStreaming"] == true || waits {
            return false;
        }
        // OMP does not count this as work, although it asks the model for it.
        if state["isCompacting"] == true {
            self.was_quiet = false;
            return false;
        }
        // What a command prints follows a moment after its work.
        if rpc.owes_output() && !self.interrupted() {
            if !std::mem::replace(&mut self.was_quiet, true) {
                return false;
            }
            // Nothing comes any more.
            rpc.printed = true;
            if !self.held.is_empty() {
                return false;
            }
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
        state.dialogs.clear();
    }
}
/// The messages among `commands`.
fn texts(commands: &[Command]) -> Vec<String> {
    let texts = commands.iter().filter_map(Command::text);
    texts.map(str::to_owned).collect()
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
/// What every open session of an OMP with these `commands` can do.
pub(crate) fn capabilities(commands: &[RuntimeCommand]) -> RuntimeCapabilities {
    RuntimeCapabilities {
        live_session: true,
        steer: true,
        queue: true,
        questions: true,
        interrupt: true,
        set_model: true,
        commands: true,
        compact: commands::compact(commands),
        images: true,
        fork: true,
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
        let commands = self.commands().unwrap_or_default();
        let state = self.conversation.state();
        let knows = |command| state.knows(command).is_ok();
        let mut efforts = state.efforts.clone();
        efforts.retain(|_| knows(EFFORT));
        RuntimeCapabilities {
            steer: knows(STEER),
            queue: knows(QUEUE),
            set_model: knows(MODEL),
            efforts,
            images: state.reads_images != Some(false),
            ..capabilities(&commands)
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
        let ended = self
            .runtime
            .run(request, on_event, cancel, Some(&self.conversation));
        if let Some(commands) = self.conversation.state().commands.clone() {
            let id = self.runtime.config.id.clone();
            let commands = commands::everywhere(commands);
            self.runtime.sessions.known().insert(id, commands);
        }
        ended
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
    /// Every answer is checked here, so what the turn's thread sends on is one
    /// OMP takes.
    fn respond(&self, request_id: &str, reply: &RuntimeReply) -> Result<(), RuntimeError> {
        let mut state = self.conversation.state();
        if matches!(state.phase, Phase::Idle | Phase::Ending) {
            return Err(question_closed());
        }
        let asked = |dialog: &Dialog| dialog.id == request_id;
        let at = state.dialogs.iter().position(asked);
        let at = at.ok_or_else(question_closed)?;
        let dialog = &state.dialogs[at];
        let command = Command::Answer {
            frame: dialog.answer(reply)?,
            ends_turn: dialog.ends_turn() && matches!(reply, RuntimeReply::Cancelled {}),
        };
        state.dialogs.remove(at);
        state.inbox.push_back((command, None));
        Ok(())
    }
    /// Those of the conversation's last process, or, before it had one, those
    /// this runtime has everywhere. None are known before its first turn.
    fn commands(&self) -> Result<Vec<RuntimeCommand>, RuntimeError> {
        if let Some(commands) = self.conversation.state().commands.clone() {
            return Ok(commands);
        }
        Ok(self.runtime.sessions.commands(&self.runtime.config.id))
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
            state.knows(MODEL)?;
            if matches!(state.phase, Phase::Idle | Phase::Ending) {
                if state.model.as_deref() != chosen {
                    state.model = chosen.map(str::to_owned);
                    state.efforts.clear();
                    state.effort = None;
                    state.reads_images = None;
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
            state.knows(EFFORT)?;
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
