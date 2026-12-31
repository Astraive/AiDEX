//! OMP's RPC mode: one JSON object per line. It is not JSON-RPC: a command
//! carries its `type` and an `id` its `response` repeats, OMP reports what
//! happens in frames of its own types, and it asks for input with
//! `extension_ui_request`, which only an `extension_ui_response` answers.
use super::{
    approvals::Calls,
    chunks::Chunks,
    commands,
    details::Details,
    images::{self, Images},
    launch::argument,
    session::levels,
};
use crate::{state::error, transport::Transport};
use aidex_core::CancelToken;
use aidex_native_sessions::{
    RuntimeCommand, RuntimeError, RuntimeEvent, RuntimeOperation, RuntimeRequest,
};
use aidex_providers::Role;
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::PathBuf};
/// The events of a turn AiDEX reads (`details.rs`). `message_end` repeats a whole
/// message, but nothing else has its usage. The others are of no use here, and
/// `agent_end` repeats the whole transcript.
const EVENTS: [&str; 13] = [
    "message_update",
    "message_end",
    "tool_execution_start",
    "tool_execution_update",
    "tool_execution_end",
    "queue_update",
    "todo_auto_clear",
    "auto_compaction_start",
    "auto_compaction_end",
    "auto_retry_start",
    "retry_fallback_applied",
    "thinking_level_changed",
    "notice",
];
/// The state of one OMP process and of the last prompt AiDEX sent it.
#[derive(Default)]
pub(crate) struct Rpc {
    seq: u64,
    /// The conversation OMP was started to continue, and its id.
    pub conversation: PathBuf,
    pub session: String,
    /// The conversation has messages already, so OMP must not open an empty one.
    pub continued: bool,
    /// The messages of the user that wait in OMP.
    pub waiting: Waiting,
    /// Those that wait no longer. OMP can still put them back, until it says
    /// anything else.
    taken: Vec<String>,
    /// Those the agent has already, although OMP still lists them.
    listed: Vec<String>,
    /// The turn's own message is still to come.
    begins: bool,
    /// The turn is being interrupted, so a message that no longer waits was
    /// withdrawn.
    pub stopping: bool,
    /// The tool calls of the turn.
    pub calls: Calls,
    /// OMP has the conversation open.
    opened: bool,
    /// The model AiDEX selected, `None` for OMP's own choice.
    pub model: Option<String>,
    /// The process stays open for more turns, so the efforts of its model are
    /// of interest: those there are, and the one in use.
    pub live: bool,
    pub efforts: Vec<String>,
    pub effort: Option<String>,
    /// The workspace is trusted, so commands that are programs count.
    pub trusted: bool,
    /// The commands it offers. OMP lists them when it starts and when they
    /// change; `None` before that.
    pub commands: Option<Vec<RuntimeCommand>>,
    /// What this version was asked for and does not know.
    pub unknown: BTreeSet<&'static str>,
    /// The turn's message is a command that OMP reads as a text.
    pub unrun: bool,
    /// The effort a person chose, when the model does not have it.
    pub lacks: Option<String>,
    /// Whether the model reads images; `None` while OMP did not say.
    pub reads_images: Option<bool>,
    /// The turn's messages, for a model that does not read images, had some.
    pub images_left_out: bool,
    /// What OMP reports beside the text.
    pub details: Details,
    /// The model of an open conversation when the turn began, by its own name.
    pub begun_with: Option<String>,
    /// Id of the prompt in flight; empty before one is sent.
    prompt: String,
    /// OMP answered the prompt command, so what settles now is this prompt.
    accepted: bool,
    /// OMP completed the prompt, but work it runs in the background may still
    /// add to the reply.
    pub answered: bool,
    /// The prompt was a command OMP ran itself.
    handled: bool,
    /// What it had to say came, or nothing will.
    pub printed: bool,
    /// The agent took up a message during the turn and owes its reply. The
    /// prompt's own outcome does not tell of a reply that came to it later.
    owes_reply: bool,
    /// Why the model did not give that reply, unless OMP tries again.
    pub failed: Option<RuntimeError>,
    /// Id of the message the last text belonged to.
    message: String,
    chunks: Chunks,
}
/// The messages that wait for the running turn, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Waiting {
    /// They join the turn at its next step.
    pub steering: Vec<String>,
    /// They follow it.
    pub queued: Vec<String>,
}
impl Waiting {
    /// The messages an interrupted turn gave back.
    pub fn withdrawn(data: &Value) -> Vec<String> {
        ["steering", "followUp"]
            .iter()
            .filter_map(|name| data[name].as_array())
            .flatten()
            .filter_map(|message| message["text"].as_str())
            .map(str::to_owned)
            .collect()
    }
    pub fn all(&self) -> Vec<String> {
        [self.steering.as_slice(), &self.queued].concat()
    }
    pub fn of(frame: &Value) -> Self {
        let texts = |name: &str| {
            let texts = frame[name].as_array().into_iter().flatten();
            texts.filter_map(Value::as_str).map(str::to_owned).collect()
        };
        Self {
            steering: texts("steering"),
            queued: texts("followUp"),
        }
    }
    /// Take out one message with `text`. Returns whether there was one.
    fn remove(&mut self, text: &str) -> bool {
        [&mut self.steering, &mut self.queued]
            .into_iter()
            .any(|texts| {
                let at = texts.iter().position(|waits| waits == text);
                at.map(|at| texts.remove(at)).is_some()
            })
    }
    pub fn event(&self) -> RuntimeEvent {
        RuntimeEvent::Queue {
            steering: self.steering.clone(),
            queued: self.queued.clone(),
        }
    }
    /// What `later` does not have any more, in the order it was taken up.
    fn gone(&self, later: &Self) -> Vec<String> {
        let mut left = later.all();
        [&self.steering, &self.queued]
            .into_iter()
            .flatten()
            .filter(|text| match left.iter().position(|other| other == *text) {
                Some(at) => {
                    left.remove(at);
                    false
                }
                None => true,
            })
            .cloned()
            .collect()
    }
}
enum Reply {
    Data(Value),
    /// OMP refused the command; the value is its `error`.
    Refused(Value),
}
impl Rpc {
    fn id(&mut self) -> String {
        self.seq += 1;
        format!("aidex-{}", self.seq)
    }
    /// Agree on protocol version 2, which splits frames above 1 MiB instead of
    /// dropping them, and on text as it grows instead of the whole message
    /// each time. An OMP without either refuses the command, and the turn
    /// works the same way with what it does send. Reading the state then
    /// proves the process speaks the protocol.
    ///
    /// Only an open conversation can answer a question, so only there OMP may
    /// ask several in one dialog.
    pub fn start(
        &mut self,
        t: &mut Transport,
        cancel: &CancelToken,
    ) -> Result<Value, RuntimeError> {
        let commands = [
            ("negotiate_protocol", json!({"protocolVersion":2})),
            (
                "set_event_filter",
                json!({"events":EVENTS,"messageUpdates":"delta"}),
            ),
            ("set_subagent_subscription", json!({"level":"progress"})),
            ("set_ask_dialog", json!({"enabled":true})),
        ];
        let asks = self.live;
        let wanted = |command: &&str| asks || *command != "set_ask_dialog";
        for (command, params) in commands.into_iter().filter(|(command, _)| wanted(command)) {
            self.request(t, command, params, cancel)?;
        }
        self.call(t, "get_state", json!({}), cancel)
    }
    /// The next whole frame.
    pub fn next(&mut self, t: &mut Transport, cancel: &CancelToken) -> Result<Value, RuntimeError> {
        loop {
            let frame = t.next(cancel)?;
            if let Some(frame) = self.whole(t, frame)? {
                return Ok(frame);
            }
        }
    }
    /// The next whole frame that is there already, for a caller that has more to
    /// look after than frames.
    pub fn poll(
        &mut self,
        t: &mut Transport,
        cancel: &CancelToken,
    ) -> Result<Option<Value>, RuntimeError> {
        if cancel.is_stopped() {
            t.stop();
            return Err(error("cancelled", "Runtime cancelled"));
        }
        match t.poll()? {
            Some(frame) => self.whole(t, frame),
            None => Ok(None),
        }
    }
    /// `frame`, or the one it is the last part of.
    fn whole(&mut self, t: &Transport, frame: Value) -> Result<Option<Value>, RuntimeError> {
        if frame["type"] != "rpc_chunk" {
            self.chunks.idle()?;
            self.note(&frame);
            return Ok(Some(frame));
        }
        let frame = self.chunks.push(&frame)?.map(|frame| t.scrub_frame(frame));
        if let Some(frame) = &frame {
            self.note(frame);
        }
        Ok(frame)
    }
    /// Learn what OMP says about itself at any time: its commands, and a model
    /// or a thinking level it changed without AiDEX.
    fn note(&mut self, frame: &Value) {
        match frame["type"].as_str() {
            Some("available_commands_update") => {
                self.commands = commands::read(frame, self.trusted).or(self.commands.take());
            }
            Some("config_update" | "thinking_level_changed") if self.live => {
                let level = frame["thinkingLevel"].as_str();
                if let Some(level) = level.filter(|level| *level != "inherit") {
                    self.effort = Some(level.to_owned());
                }
                self.reads_images = images::read_by(&frame["model"]).or(self.reads_images);
                // The next turn then selects its own model again.
                if let Some(model) = model_name(&frame["model"])
                    && self
                        .begun_with
                        .as_ref()
                        .is_some_and(|begun| *begun != model)
                {
                    self.begun_with = Some(model.clone());
                    self.model = Some(model);
                }
            }
            _ => {}
        }
    }
    /// Make sure OMP works in the workspace, select the model, if one was
    /// chosen, and return the native session id.
    pub fn open(
        &mut self,
        t: &mut Transport,
        model: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<String, RuntimeError> {
        // An OMP that cannot enter the workspace stays in the folder it started
        // in and may report no error. It then refuses this conversation,
        // because it belongs to another folder.
        if !self.opened {
            let conversation = json!({"sessionPath":argument(&self.conversation)});
            let opened = self.call(t, "switch_session", conversation, cancel)?;
            if opened["cancelled"] != false {
                return Err(error(
                    "launch_failed",
                    "OMP could not open the workspace folder",
                ));
            }
        }
        if let Some(model) = model
            && self.model.as_deref() != Some(model)
        {
            self.call(t, "set_model", model_choice(model)?, cancel)?;
            self.model = Some(model.to_owned());
        }
        let state = self.call(t, "get_state", json!({}), cancel)?;
        // OMP starts a new conversation when it cannot read the one it is
        // given. That one is empty and saved elsewhere.
        if state["sessionId"] != self.session.as_str() {
            return Err(error(
                "resume_unavailable",
                "OMP opened another conversation than the saved one",
            ));
        }
        if self.continued && state["messageCount"] == 0 {
            return Err(error(
                "resume_unavailable",
                "OMP opened the saved conversation without its messages",
            ));
        }
        self.opened = true;
        self.reads_images = images::read_by(&state["model"]);
        self.details.window = [
            &state["contextUsage"]["contextWindow"],
            &state["model"]["contextWindow"],
        ]
        .into_iter()
        .find_map(Value::as_u64);
        if self.live {
            self.begun_with = model_name(&state["model"]);
            self.choose_effort(t, &state, cancel)?;
        }
        Ok(self.session.clone())
    }
    /// Use the chosen effort, if the model has it, and learn which it has. An
    /// OMP that has no such command says nothing about them.
    fn choose_effort(
        &mut self,
        t: &mut Transport,
        state: &Value,
        cancel: &CancelToken,
    ) -> Result<(), RuntimeError> {
        let wanted = self.effort.take();
        self.lacks = None;
        self.effort = state["thinkingLevel"].as_str().map(str::to_owned);
        self.efforts = match self.request(t, "get_available_thinking_levels", json!({}), cancel)? {
            Reply::Data(data) => levels(&data),
            Reply::Refused(_) => vec![],
        };
        let Some(wanted) = wanted else {
            return Ok(());
        };
        if !self.efforts.contains(&wanted) {
            self.lacks = Some(wanted);
            return Ok(());
        }
        if self.effort.as_ref() != Some(&wanted) {
            self.call(t, "set_thinking_level", json!({"level":wanted}), cancel)?;
            self.effort = Some(wanted);
        }
        Ok(())
    }
    /// The request's message, when it is a command and all there is to say.
    /// OMP has to read the conversation before it otherwise, as one text, in
    /// which it runs nothing. AiDEX's instructions are not part of a command.
    pub fn command(&mut self, r: &RuntimeRequest, handoff: bool) -> Option<String> {
        self.unrun = false;
        let last = r.messages.last().filter(|m| m.role == Role::User)?;
        let commands = self.commands.as_deref().unwrap_or_default();
        let recovers = r.operation == RuntimeOperation::Resume
            && r.runtime_ref
                .as_ref()
                .is_some_and(|saved| saved["run_id"] == r.run_id);
        if !self.live || recovers || !commands::runs(commands, &last.content) {
            return None;
        }
        self.unrun = handoff || r.messages.len() > 1;
        (!self.unrun).then(|| last.content.clone())
    }
    /// The images of the request's messages, for [`prompt`](Self::prompt).
    pub fn images(&mut self, r: &RuntimeRequest) -> Result<Vec<Value>, RuntimeError> {
        let images = Images::of(r, self.reads_images)?;
        self.images_left_out = images.left_out;
        Ok(images.sent)
    }
    /// Send a message that starts a turn. What came before it belongs to no turn.
    pub fn prompt(
        &mut self,
        t: &mut Transport,
        message: &str,
        images: Vec<Value>,
    ) -> Result<(), RuntimeError> {
        self.waiting = Waiting::default();
        self.taken.clear();
        self.listed.clear();
        self.begins = true;
        self.stopping = false;
        self.calls.clear();
        self.details.begin();
        self.message.clear();
        self.prompt = self.id();
        self.accepted = false;
        self.answered = false;
        self.handled = false;
        self.printed = false;
        self.owes_reply = false;
        self.failed = None;
        let mut prompt = json!({"type":"prompt","id":self.prompt,"message":message});
        if images.is_empty() {
            return t.send(prompt);
        }
        prompt["images"] = Value::Array(images);
        t.send_within(prompt, images::MOST_BYTES)
    }
    /// Send a command without waiting for its response, which will have the id
    /// this returns.
    pub fn send(
        &mut self,
        t: &Transport,
        command: &str,
        mut params: Value,
    ) -> Result<String, RuntimeError> {
        let id = self.id();
        params["type"] = json!(command);
        params["id"] = json!(id);
        t.send(params)?;
        Ok(id)
    }
    /// Send a command and wait for its response. A refused command is an
    /// error.
    pub fn call(
        &mut self,
        t: &mut Transport,
        command: &str,
        params: Value,
        cancel: &CancelToken,
    ) -> Result<Value, RuntimeError> {
        match self.request(t, command, params, cancel)? {
            Reply::Data(data) => Ok(data),
            Reply::Refused(reason) => Err(failure(&reason)),
        }
    }
    /// Frames that arrive while a command waits before a prompt belong to no
    /// turn. A dialog among them is still dismissed, since OMP may hold the
    /// response back until it is answered.
    fn request(
        &mut self,
        t: &mut Transport,
        command: &str,
        params: Value,
        cancel: &CancelToken,
    ) -> Result<Reply, RuntimeError> {
        let id = self.send(t, command, params)?;
        loop {
            let frame = self.next(t, cancel)?;
            if frame["type"] == "response" && frame["id"] == id {
                return Ok(if frame["success"] == true {
                    Reply::Data(frame.get("data").cloned().unwrap_or_else(|| json!({})))
                } else {
                    Reply::Refused(frame["error"].clone())
                });
            }
            if let Some(reply) = dismissal(&frame) {
                t.send(reply)?;
            }
        }
    }
    /// What changed in the messages that wait: those the agent took up, each of
    /// which starts a reply of its own, and what waits now.
    pub fn queue(&mut self, frame: &Value) -> Vec<RuntimeEvent> {
        if frame["type"] == "queue_update" {
            return self.lists(Waiting::of(frame)).into_iter().collect();
        }
        let mut taken = std::mem::take(&mut self.taken);
        let message = &frame["message"];
        let mut still_listed = false;
        if frame["type"] == "message_end" && message["role"] == "user" {
            let begins = std::mem::take(&mut self.begins) && !self.handled;
            let text = message["content"][0]["text"].as_str().unwrap_or_default();
            if !begins && taken.is_empty() && self.waiting.remove(text) {
                still_listed = true;
                self.listed.push(text.into());
                taken.push(text.into());
            }
        }
        if !taken.is_empty() {
            self.message.clear();
            self.owes_reply = true;
        }
        let messages = taken.into_iter();
        let mut events: Vec<_> = messages
            .map(|text| RuntimeEvent::UserMessage { text })
            .collect();
        if still_listed {
            events.push(self.waiting.event());
        }
        events
    }
    /// OMP lists the messages that wait.
    fn lists(&mut self, mut now: Waiting) -> Option<RuntimeEvent> {
        self.listed.retain(|text| now.remove(text));
        if now == self.waiting {
            return None;
        }
        let before = std::mem::replace(&mut self.waiting, now);
        for text in self.waiting.gone(&before) {
            if let Some(at) = self.taken.iter().position(|taken| *taken == text) {
                self.taken.remove(at);
            }
        }
        if !self.stopping {
            self.taken.extend(before.gone(&self.waiting));
        }
        Some(self.waiting.event())
    }
    /// The text a frame adds to the reply. A reply is one text, so each message
    /// after its first starts a paragraph of its own.
    pub fn text(&mut self, frame: &Value) -> Option<RuntimeEvent> {
        let text = match frame["type"].as_str()? {
            "message_update" if frame["assistantMessageEvent"]["type"] == "text_delta" => {
                let delta = frame["assistantMessageEvent"]["delta"].as_str()?;
                let message = frame["messageId"].as_str().unwrap_or_default();
                let earlier = std::mem::replace(&mut self.message, message.into());
                if earlier.is_empty() || earlier == message {
                    delta.to_owned()
                } else {
                    format!("\n\n{delta}")
                }
            }
            // The output of a slash command OMP ran itself, one part at a time.
            "command_output" => {
                let output = commands::plain(frame["text"].as_str()?);
                let earlier = std::mem::replace(&mut self.message, "command".into());
                let gap = if earlier.is_empty() { "" } else { "\n" };
                format!("{gap}{output}")
            }
            _ => return None,
        };
        Some(RuntimeEvent::TextDelta {
            text: aidex_events::redact_text(&text).into_owned(),
        })
    }
    /// What a frame of the turn shows the user.
    pub fn events(&mut self, frame: &Value) -> Vec<RuntimeEvent> {
        let mut events = self.queue(frame);
        self.replied(frame);
        events.extend(self.text(frame));
        events.extend(self.details.read(frame));
        events
    }
    /// Learn how the reply to a message the agent took up ended.
    fn replied(&mut self, frame: &Value) {
        let message = &frame["message"];
        if frame["type"] != "message_end" || message["role"] != "assistant" || !self.owes_reply {
            return;
        }
        self.failed = (message["stopReason"] == "error").then(|| {
            let (reason, status) = (&message["errorMessage"], &message["errorStatus"]);
            failure(&json!({"message":reason,"httpStatus":status}))
        });
        // A tool call goes on with another one.
        self.owes_reply = self.failed.is_some() || message["stopReason"] == "toolUse";
    }
    /// Whether the prompt was a command that has printed nothing yet.
    pub fn owes_output(&self) -> bool {
        self.handled && !self.printed
    }
    /// Whether this frame ends the turn. Only the outcome of AiDEX's own
    /// prompt does: other frames may report errors (an extension that failed,
    /// a request OMP tries again) while the turn goes on.
    pub fn completed(&mut self, frame: &Value) -> Result<bool, RuntimeError> {
        match frame["type"].as_str() {
            Some("response") if frame["id"] == self.prompt => {
                if frame["success"] != true {
                    return Err(failure(&frame["error"]));
                }
                self.accepted = true;
                // OMP handled the message itself and starts no agent turn, so
                // nothing else reports its end.
                self.handled = frame["data"]["agentInvoked"] == false;
                Ok(self.handled)
            }
            // It answers `compact` and `handoff` at once and works on them
            // afterwards. What they print then is the end of that.
            Some("command_output") => {
                self.printed = true;
                Ok(self.handled)
            }
            Some("auto_compaction_end") => Ok(self.answered || self.handled),
            Some("prompt_result") if frame["id"] == self.prompt => {
                match frame["status"].as_str() {
                    Some("completed") => {}
                    Some("aborted") => {
                        return Err(error(
                            "runtime_failed",
                            "OMP stopped before it finished its reply",
                        ));
                    }
                    _ => return Err(failure(&frame["error"])),
                }
                // `session_settled` follows once the background work is done.
                self.answered = true;
                Ok(frame["sessionSettled"] != false)
            }
            Some("session_settled") => Ok(self.accepted),
            _ => Ok(false),
        }
    }
}
/// OMP names a model by its provider and its id there.
pub(crate) fn model_choice(model: &str) -> Result<Value, RuntimeError> {
    let (provider, id) = model
        .split_once('/')
        .ok_or_else(|| error("model_invalid", "OMP model must be provider/model"))?;
    Ok(json!({"provider":provider,"modelId":id}))
}
/// The name AiDEX has for a model OMP describes.
fn model_name(model: &Value) -> Option<String> {
    let (provider, id) = model["provider"].as_str().zip(model["id"].as_str())?;
    Some(format!("{provider}/{id}"))
}
/// What `frame` answers to the command `id`; `None` when it is something else.
pub(crate) fn response(frame: &Value, id: &str) -> Option<Result<Value, RuntimeError>> {
    (frame["type"] == "response" && frame["id"] == id).then(|| {
        if frame["success"] == true {
            Ok(frame.get("data").cloned().unwrap_or_else(|| json!({})))
        } else {
            Err(failure(&frame["error"]))
        }
    })
}
/// The answer to the dialog `id` that chooses nothing.
pub(crate) fn dismissed(id: &Value) -> Value {
    json!({"type":"extension_ui_response","id":id,"cancelled":true})
}
/// The answer that closes a dialog OMP opened without choosing anything: a
/// question stays unanswered and a confirmation is not given. `None` for every
/// other frame, also for the notifications of the same type (a status line, a
/// widget, a title), which OMP does not wait on.
pub(crate) fn dismissal(frame: &Value) -> Option<Value> {
    if frame["type"] != "extension_ui_request" || !frame["id"].is_string() {
        return None;
    }
    if matches!(
        frame["method"].as_str()?,
        "notify"
            | "setStatus"
            | "setWidget"
            | "setTitle"
            | "set_editor_text"
            | "open_url"
            | "cancel"
    ) {
        return None;
    }
    Some(dismissed(&frame["id"]))
}
/// The error behind the one thing OMP says in plain text: it stays out of the
/// workspace, because it could not take over the project's settings.
pub(crate) fn outside_workspace(line: &[u8]) -> Option<RuntimeError> {
    String::from_utf8_lossy(line)
        .contains("Could not switch to resumed project")
        .then(|| {
            error(
                "launch_failed",
                "OMP could not open the project. Its settings file (.omp/config.yml) may be damaged",
            )
        })
}
/// The error for a command another version of OMP does not have.
pub(crate) fn not_known() -> RuntimeError {
    error(
        RuntimeError::UNSUPPORTED,
        "The OMP in use cannot do this. It is probably another version than the one AiDEX comes \
         with.",
    )
}
/// A closed error for a failure OMP reported: a plain string, or an object
/// with `message` and, for a model provider's failure, `httpStatus`. The text
/// itself is never passed on, since a provider can reflect a credential in it.
fn failure(reason: &Value) -> RuntimeError {
    if reason
        .as_str()
        .is_some_and(|reason| reason.starts_with("Unknown command: "))
    {
        return not_known();
    }
    let status = reason["httpStatus"].as_u64().filter(|s| *s < 1000);
    let message = reason
        .as_str()
        .or(reason["message"].as_str())
        .unwrap_or("")
        .to_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| message.contains(word));
    if matches!(status, Some(401 | 403))
        || says(&[
            "unauthorized",
            "authenticat",
            "api key",
            "login",
            "log in",
            "credential",
        ])
    {
        return error(
            "auth_required",
            "OMP needs a valid credential for the selected model",
        );
    }
    if says(&["model not found", "no model"]) {
        return error("model_invalid", "OMP does not know the selected model");
    }
    error(
        "runtime_failed",
        &match status {
            Some(status) => format!("The model provider answered OMP with HTTP status {status}"),
            None => "OMP could not complete the request".into(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn prompted() -> Rpc {
        Rpc {
            prompt: "aidex-1".into(),
            ..Rpc::default()
        }
    }
    fn accepted() -> Rpc {
        Rpc {
            accepted: true,
            ..prompted()
        }
    }
    fn result(status: &str, settled: bool) -> Value {
        json!({"type":"prompt_result","id":"aidex-1","agentInvoked":true,"status":status,"sessionSettled":settled})
    }
    /// An event in one line.
    fn line(event: &RuntimeEvent) -> String {
        match event {
            RuntimeEvent::ThinkingDelta { text } => format!("thinks {text:?}"),
            RuntimeEvent::TextDelta { text } => format!("says {text:?}"),
            RuntimeEvent::ToolProgress {
                call_id,
                tool_name,
                status,
                ..
            } => format!("{call_id} {tool_name} {status:?}"),
            RuntimeEvent::ToolDetail {
                call_id,
                part,
                text,
                truncated: false,
            } => format!("{call_id} {part:?} {text}"),
            RuntimeEvent::Usage { usage } => {
                assert_eq!(usage.cost_micro_usd, None);
                let count = |tokens: Option<u64>| tokens.unwrap();
                format!(
                    "used {} in, {} out, {} cached; {} of {}",
                    count(usage.input_tokens),
                    count(usage.output_tokens),
                    count(usage.cache_read_tokens),
                    count(usage.context_tokens),
                    count(usage.context_window),
                )
            }
            RuntimeEvent::Todos { phases } => {
                let phase = |phase: &aidex_events::TodoPhase| {
                    let items = phase.items.iter();
                    let items = items.map(|item| format!("{} {:?}", item.text, item.status));
                    format!("{}: {}", phase.name, items.collect::<Vec<_>>().join(", "))
                };
                phases.iter().map(phase).collect::<Vec<_>>().join("; ")
            }
            RuntimeEvent::Subagent {
                id,
                name,
                status,
                description,
                current_tool,
                tool_calls,
                tokens,
            } => format!(
                "{name} {id} {status:?} {:?} in {:?}, {} calls, {} tokens",
                description.as_deref().unwrap_or_default(),
                current_tool.as_deref().unwrap_or_default(),
                tool_calls.unwrap_or(0),
                tokens.unwrap_or(0),
            ),
            RuntimeEvent::Notice {
                level,
                message,
                source,
            } => format!("{level:?} {:?}: {message}", source.as_deref().unwrap_or("")),
            event => panic!("{event:?}"),
        }
    }
    /// The frames of a turn OMP 18.8.7 did, with a model server that said what
    /// to do, and those of a compaction and of a command after it. Most of its
    /// repetitions are left out, and its folders have other names.
    const WORK: &str = include_str!("../../tests/omp_18_8_7_work.jsonl");
    #[test]
    fn recorded_frames_report_what_omp_did() {
        let none: &[&str] = &[];
        let looks = |status: &str, about: &str, rest: &str| {
            vec![format!("task Looker {status} {about:?} in {rest}")]
        };
        let look = "LOOK AROUND the project.";
        let running = |rest: &str| looks("Running", look, rest);
        let own = |lines: &[&str]| lines.iter().map(|&line| line.to_owned()).collect();
        let expected: Vec<(&str, Vec<String>)> = vec![
            (
                "extension_ui_request",
                own(&[r#"Warning "": The extension is on"#]),
            ),
            // The user's own message has no usage.
            ("message_end", own(none)),
            ("message_update", own(none)),
            ("message_update", own(&[r#"thinks "First ""#])),
            ("message_update", own(&[r#"thinks "a plan.""#])),
            ("message_update", own(none)),
            ("message_update", own(none)),
            ("message_update", own(&[r#"says "Working.""#])),
            ("message_update", own(none)),
            // The call as the model writes it.
            ("message_update", own(none)),
            ("message_update", own(none)),
            ("message_update", own(none)),
            (
                "message_end",
                own(&["used 180 in, 20 out, 1000 cached; 1200 of 128000"]),
            ),
            (
                "tool_execution_start",
                own(&[
                    "call_0 todo Started",
                    r#"call_0 Arguments {"list":[{"items":["Compile","Test"],"phase":"Build"}],"op":"init"}"#,
                ]),
            ),
            (
                "tool_execution_end",
                own(&[
                    "call_0 Result Remaining items (2):\n  - Compile [in_progress] (Build)\n  - Test [pending] (Build)\nOverall: 0/2 done, 2 open.\nActive phase 1/1 \"Build\" (0/2).\n  Build:\n    - [ ] Compile (in progress)\n    - [ ] Test",
                    "call_0 todo Completed",
                    "Build: Compile InProgress, Test Pending",
                ]),
            ),
            ("message_update", own(none)),
            ("message_update", own(&[r#"thinks "\n\nFirst ""#])),
            // The tokens add up, and the context is that of the last reply.
            (
                "message_end",
                own(&["used 460 in, 40 out, 2000 cached; 1300 of 128000"]),
            ),
            (
                "tool_execution_start",
                own(&[
                    "call_1 bash Started",
                    r#"call_1 Arguments {"command":"for n in one two three; do echo $n; sleep 0.4; done"}"#,
                ]),
            ),
            ("tool_execution_update", own(&["call_1 Output one\n"])),
            (
                "tool_execution_end",
                own(&[
                    "call_1 Result one\ntwo\nthree\n\n\nWall time: 1.29 seconds",
                    "call_1 bash Completed",
                ]),
            ),
            ("message_end", own(none)),
            // The model gave no reply.
            (
                "message_end",
                own(&["used 460 in, 40 out, 2000 cached; 1300 of 128000"]),
            ),
            (
                "auto_retry_start",
                own(&[
                    r#"Warning "retry": The model did not answer. OMP asks again in 1 s (attempt 1 of 10)."#,
                ]),
            ),
            (
                "tool_execution_start",
                own(&[
                    "call_2 bash Started",
                    r#"call_2 Arguments {"command":"echo no such file >&2; exit 3"}"#,
                ]),
            ),
            (
                "tool_execution_update",
                own(&["call_2 Output no such file\n"]),
            ),
            (
                "tool_execution_end",
                own(&[
                    "call_2 Result no such file\n\n\nWall time: 0.09 seconds\n\nCommand exited with code 3",
                    "call_2 bash Failed",
                ]),
            ),
            (
                "extension_ui_request",
                own(&["asks Which size? Small, Large (More room)"]),
            ),
            (
                "tool_execution_start",
                own(&[
                    "call_3 ask Started",
                    r#"call_3 Arguments {"questions":[{"id":"size","options":[{"label":"Small"},{"description":"More room","label":"Large"}],"question":"Which size?"}]}"#,
                ]),
            ),
            (
                "tool_execution_end",
                own(&["call_3 Result User selected: Large", "call_3 ask Completed"]),
            ),
            (
                "tool_execution_start",
                own(&[
                    "call_4 task Started",
                    r#"call_4 Arguments {"context":"A project.","tasks":[{"agent":"task","name":"Looker","solutionSpace":"Any","task":"LOOK AROUND the project."}]}"#,
                ]),
            ),
            (
                "subagent_lifecycle",
                looks("Running", "", r#""", 0 calls, 0 tokens"#),
            ),
            ("subagent_progress", running(r#""", 0 calls, 0 tokens"#)),
            (
                "subagent_progress",
                running(r#""bash", 1 calls, 200 tokens"#),
            ),
            ("subagent_progress", running(r#""", 1 calls, 200 tokens"#)),
            ("subagent_progress", running(r#""", 1 calls, 500 tokens"#)),
            (
                "subagent_progress",
                running(r#""yield", 2 calls, 500 tokens"#),
            ),
            ("subagent_progress", running(r#""", 2 calls, 500 tokens"#)),
            (
                "subagent_progress",
                looks("Completed", look, r#""", 2 calls, 500 tokens"#),
            ),
            // It says so twice.
            ("subagent_lifecycle", own(none)),
            (
                "tool_execution_end",
                own(&[
                    "call_4 Result <task-result id=\"Looker\" agent=\"task\" status=\"completed\" duration=\"886ms\">\n<meta lines=\"1\" size=\"10B\" />\n<output>\n\"Working.\"\n</output>\n</task-result>",
                    "call_4 task Completed",
                ]),
            ),
            (
                "tool_execution_end",
                own(&[
                    "call_6 Result Remaining items (1):\n  - Test [in_progress] (Build)\nOverall: 1/2 done, 1 open.\nActive phase 1/1 \"Build\" (1/2).\n  Build:\n    - [X] Compile\n    - [ ] Test (in progress)",
                    "call_6 todo Completed",
                    "Build: Compile Completed, Test InProgress",
                ]),
            ),
            (
                "auto_compaction_start",
                own(&[r#"Info "compaction": OMP is shortening the conversation."#]),
            ),
            (
                "auto_compaction_end",
                own(&[
                    r#"Info "compaction": OMP shortened the conversation to make room for more."#,
                ]),
            ),
            (
                "notice",
                own(&[
                    r#"Info "priority": The current model has no service-tier control for /fast to toggle."#,
                ]),
            ),
        ];
        let mut rpc = accepted();
        rpc.details.window = Some(128_000);
        rpc.details.begin();
        let frames: Vec<Value> = WORK
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(frames.len(), expected.len());
        for (at, (frame, (kind, expected))) in frames.iter().zip(expected).enumerate() {
            assert_eq!(frame["type"], kind, "frame {at}");
            let mut reported: Vec<_> = rpc.events(frame).iter().map(line).collect();
            if dismissal(frame).is_some() {
                let dialog = crate::omp::questions::Dialog::read(frame).unwrap();
                reported.extend(dialog.questions.iter().map(|question| {
                    let options = question.options.iter().map(|option| {
                        let about = option.description.as_ref();
                        let about = about.map(|about| format!(" ({about})")).unwrap_or_default();
                        format!("{}{about}", option.label)
                    });
                    let options = options.collect::<Vec<_>>().join(", ");
                    format!("asks {} {options}", question.text)
                }));
            }
            assert_eq!(reported, expected, "frame {at}");
        }
    }
    #[test]
    fn dialogs_are_dismissed_and_notifications_get_no_answer() {
        for method in [
            "select",
            "confirm",
            "input",
            "editor",
            "ask",
            "later_dialog",
        ] {
            assert_eq!(
                dismissal(&json!({"type":"extension_ui_request","id":"ui-1","method":method})),
                Some(json!({"type":"extension_ui_response","id":"ui-1","cancelled":true})),
                "{method}"
            );
        }
        for method in [
            "notify",
            "setStatus",
            "setWidget",
            "setTitle",
            "set_editor_text",
            "open_url",
            "cancel",
        ] {
            assert_eq!(
                dismissal(&json!({"type":"extension_ui_request","id":"ui-1","method":method})),
                None,
                "{method}"
            );
        }
        assert_eq!(dismissal(&json!({"type":"agent_start","id":"x"})), None);
    }
    #[test]
    fn a_turn_ends_with_its_own_outcome_only() {
        for frame in [
            json!({"type":"session_settled"}),
            json!({"type":"agent_end","messages":[]}),
            json!({"type":"extension_error","error":"hook failed"}),
            json!({"type":"auto_retry_start","errorMessage":"overloaded"}),
            json!({"type":"response","id":"other","success":false,"error":"late"}),
            json!({"type":"prompt_result","id":"other","status":"error"}),
        ] {
            assert!(!prompted().completed(&frame).unwrap(), "{frame}");
        }
        let mut rpc = prompted();
        assert!(
            !rpc.completed(&json!({"type":"response","id":"aidex-1","success":true}))
                .unwrap()
        );
        assert!(rpc.completed(&json!({"type":"session_settled"})).unwrap());
        assert!(accepted().completed(&result("completed", true)).unwrap());
    }
    #[test]
    fn background_work_keeps_a_finished_reply_open_until_it_settles() {
        let mut rpc = accepted();
        assert!(!rpc.completed(&result("completed", false)).unwrap());
        assert!(rpc.completed(&json!({"type":"session_settled"})).unwrap());
    }
    #[test]
    fn a_message_omp_handles_itself_ends_with_its_response() {
        let done =
            json!({"type":"response","id":"aidex-1","success":true,"data":{"agentInvoked":false}});
        assert!(prompted().completed(&done).unwrap());
        assert!(matches!(
            prompted().text(&json!({"type":"command_output","text":"Session"})),
            Some(RuntimeEvent::TextDelta { text }) if text == "Session"
        ));
    }
    /// As OMP 18.8.7 reports two messages that waited while it compacted.
    #[test]
    fn a_message_omp_puts_back_or_lists_too_long_is_taken_up_once() {
        let mut rpc = Rpc {
            handled: true,
            ..accepted()
        };
        let mut told = vec![];
        let mut read = |frame: Value| {
            for event in rpc.events(&frame) {
                match event {
                    RuntimeEvent::UserMessage { text } => told.push(text),
                    RuntimeEvent::Queue { steering, queued } => {
                        told.push(format!("{steering:?} {queued:?}"));
                    }
                    RuntimeEvent::TextDelta { text } => told.push(text),
                    _ => {}
                }
            }
        };
        let lists = |steering: &[&str], queued: &[&str]| json!({"type":"queue_update","steering":steering,"followUp":queued});
        let user = |text: &str| json!({"type":"message_end","message":{"role":"user","content":[{"type":"text","text":text}]}});
        let says = |text: &str| json!({"type":"message_update","messageId":text,"assistantMessageEvent":{"type":"text_delta","delta":text}});
        read(lists(&["a"], &[]));
        read(lists(&[], &[]));
        read(lists(&["a"], &["b"]));
        read(user("a"));
        read(says("A"));
        read(lists(&[], &[]));
        read(user("b"));
        read(says("B"));
        assert_eq!(
            told,
            [
                r#"["a"] []"#,
                "[] []",
                r#"["a"] ["b"]"#,
                "a",
                r#"[] ["b"]"#,
                "A",
                "[] []",
                "b",
                "B"
            ]
        );
    }
    #[test]
    fn a_command_omp_goes_on_with_ends_with_what_it_prints() {
        let answer =
            json!({"type":"response","id":"aidex-1","success":true,"data":{"agentInvoked":false}});
        let output = json!({"type":"command_output","text":"Done"});
        let mut rpc = prompted();
        assert!(!rpc.owes_output());
        assert!(rpc.completed(&answer).unwrap() && rpc.owes_output());
        assert!(rpc.completed(&output).unwrap() && !rpc.owes_output());
        // One that prints before it answers owes nothing.
        let mut rpc = prompted();
        assert!(!rpc.completed(&output).unwrap());
        assert!(rpc.completed(&answer).unwrap() && !rpc.owes_output());
    }
    #[test]
    fn failures_are_read_from_strings_and_objects_and_never_quoted() {
        let refused =
            |error: Value| json!({"type":"response","id":"aidex-1","success":false,"error":error});
        for (reason, code) in [
            (json!("No API key found for provider"), "auth_required"),
            (json!("Model not found: a/b"), "model_invalid"),
            (json!("Something private broke"), "runtime_failed"),
            (json!(null), "runtime_failed"),
        ] {
            let e = prompted().completed(&refused(reason)).unwrap_err();
            assert_eq!(e.code, code);
            assert!(!e.message.contains("private"));
        }
        for (status, code) in [(401, "auth_required"), (529, "runtime_failed")] {
            let mut frame = result("error", true);
            frame["error"] = json!({"message":"private text","httpStatus":status});
            let e = accepted().completed(&frame).unwrap_err();
            assert_eq!(e.code, code);
            assert!(!e.message.contains("private"));
        }
        assert_eq!(
            accepted()
                .completed(&result("aborted", true))
                .unwrap_err()
                .code,
            "runtime_failed"
        );
    }
}
