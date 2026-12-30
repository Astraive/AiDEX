//! Contract for a runtime session that stays open between turns, so the user
//! can steer, queue and answer while it works. A runtime offers one by
//! overriding [`crate::RuntimeExecutor::open_session`]; every method here answers
//! [`RuntimeError::UNSUPPORTED`] until an implementation overrides it.
use crate::{RuntimeControl, RuntimeError, RuntimeEvent, RuntimeRequest, RuntimeResponse};
use aidex_core::CancelToken;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// What an open session of a runtime can do, as the runtime in use reports it.
/// Everything is off by default: an action that is off is not offered, and
/// calling it anyway fails with [`RuntimeError::UNSUPPORTED`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RuntimeCapabilities {
    /// [`crate::RuntimeExecutor::open_session`] opens a session. The rest is about it.
    pub live_session: bool,
    pub steer: bool,
    pub queue: bool,
    /// The runtime asks questions ([`RuntimeEvent::Question`]) and takes their
    /// answers ([`LiveRuntimeSession::respond`]).
    pub questions: bool,
    pub interrupt: bool,
    pub set_model: bool,
    /// What [`LiveRuntimeSession::set_effort`] accepts, lowest first; empty when
    /// the effort cannot be set.
    pub efforts: Vec<String>,
    pub commands: bool,
    /// [`COMPACT_COMMAND`] is one of the commands.
    pub compact: bool,
    /// A message that starts a turn can have images, as
    /// [`aidex_providers::ContentPart::Image`] parts. The runtime takes them; an
    /// open session also says no when its model does not read them.
    pub images: bool,
    /// [`crate::RuntimeExecutor::fork`] copies the runtime's own conversation.
    pub fork: bool,
}
/// The name of the command that makes the model go on with a summary of the
/// conversation. What follows it says what the summary has to keep.
pub const COMPACT_COMMAND: &str = "compact";

/// The user's reply to a [`RuntimeEvent::Question`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum RuntimeReply {
    /// One answer per question of the request.
    Answers { answers: Vec<RuntimeAnswer> },
    /// The user dismissed the questions.
    Cancelled {},
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeAnswer {
    /// The question's `id`.
    pub id: String,
    /// Labels of the chosen options, exactly as they were offered.
    #[serde(default)]
    pub selected: Vec<String>,
    /// What the user typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// A command the runtime runs when a message starts with `/<name>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeCommand {
    /// Without the leading slash.
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// What to type after the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_hint: Option<String>,
}

/// One open session of an external runtime. [`send`](Self::send) runs a turn on
/// the calling thread; the other methods are called from other threads, during
/// a turn or between two.
pub trait LiveRuntimeSession: Send + Sync {
    /// What this session can do. It can be more exact than what
    /// [`crate::RuntimeExecutor::capabilities`] says about the runtime: the efforts
    /// are those of the session's model, and known once a turn has started.
    fn capabilities(&self) -> RuntimeCapabilities {
        RuntimeCapabilities::default()
    }
    /// The effort in use, `None` while it is not known.
    fn effort(&self) -> Option<String> {
        None
    }
    /// Run one turn, with the contract of [`crate::RuntimeExecutor::execute`]: its
    /// events, its pause for an approval, which another `send` with
    /// `RuntimeOperation::Approval` continues, and its cancellation. The
    /// session stays open when the turn ends.
    fn send(
        &self,
        _request: &RuntimeRequest,
        _on_event: &mut dyn FnMut(&RuntimeEvent) -> RuntimeControl,
        _cancel: &CancelToken,
    ) -> Result<RuntimeResponse, RuntimeError> {
        Err(RuntimeError::unsupported("sending to an open session"))
    }
    /// Give the running turn a message to act on at its next step.
    fn steer(&self, _text: &str) -> Result<(), RuntimeError> {
        Err(RuntimeError::unsupported("steering"))
    }
    /// Add a message that the runtime takes up when the running turn is done,
    /// before [`send`](Self::send) returns.
    fn queue(&self, _text: &str) -> Result<(), RuntimeError> {
        Err(RuntimeError::unsupported("queueing messages"))
    }
    /// Answer the open [`RuntimeEvent::Question`] with this `request_id`.
    fn respond(&self, _request_id: &str, _reply: &RuntimeReply) -> Result<(), RuntimeError> {
        Err(RuntimeError::unsupported("answering questions"))
    }
    /// Stop the running turn. Its [`send`](Self::send) fails with `cancelled` as
    /// it does for a stopped cancel token, but the session stays open. Returns
    /// once the turn has ended, with the messages of the user it did not take up,
    /// oldest first.
    fn interrupt(&self) -> Result<Vec<String>, RuntimeError> {
        Err(RuntimeError::unsupported("interrupting"))
    }
    /// Use `model` from the next model call on; it is named as in
    /// [`RuntimeRequest::model`]. [`crate::RUNTIME_DEFAULT_MODEL`] is the
    /// runtime's own choice, which it can refuse while a turn runs.
    fn set_model(&self, _model: &str) -> Result<(), RuntimeError> {
        Err(RuntimeError::unsupported("changing the model"))
    }
    /// Use `effort`, one of [`RuntimeCapabilities::efforts`], from the next
    /// model call on.
    fn set_effort(&self, _effort: &str) -> Result<(), RuntimeError> {
        Err(RuntimeError::unsupported("changing the effort"))
    }
    /// The commands the session offers now.
    fn commands(&self) -> Result<Vec<RuntimeCommand>, RuntimeError> {
        Err(RuntimeError::unsupported("listing commands"))
    }
    /// End the session and everything it runs. Closing it again does nothing.
    fn close(&self) -> Result<(), RuntimeError> {
        Err(RuntimeError::unsupported("closing the session"))
    }
}

/// An open session, shared by the thread of its turn and those that steer it.
pub type SharedRuntimeSession = Arc<dyn LiveRuntimeSession>;
