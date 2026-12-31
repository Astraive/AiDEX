//! Calls an agent makes inside an encrypted conversation.
//!
//! A [`Conversation`] on a [`crate::ToolInvocation`] says how much its user lets the
//! agent do without asking, and who keeps the private details of the call. Such a call
//! follows the same path as every other one, and besides:
//!
//! - its permission mode ([`Autonomy`]) can only add approvals to what policy asks for;
//! - its approvals cover one call and are never answered by a session grant;
//! - policy documents are read again for it, and an approved call is refused when the
//!   policy changed while it waited;
//! - its arguments, command, diff, and error texts reach only its
//!   [`ConversationHost`]: events and the approval database, which are not encrypted,
//!   get fixed texts.

use std::{fmt, sync::Arc};

use aidex_events::{Cursor, EventError, EventKind, EventScope, EventSink};
use aidex_tools::{ToolContext, ToolPlan};

use crate::approvals::{ApprovalCard, ApprovalRecord};

/// How much a conversation's user lets its agent do without asking.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Autonomy {
    /// Ask before everything that is not read-only.
    Supervised,
    /// As [`Self::Supervised`], but edit workspace files without asking.
    AutoAcceptEdits,
    /// Falls back to [`Self::Supervised`] until an automatic reviewer exists.
    Auto,
    /// Ask only where policy asks, and before deleting a file.
    FullAccess,
}

/// What the owner of a conversation does for one of its calls. The broker calls it on
/// the thread that submitted or continued the call, holding no lock.
pub trait ConversationHost: Send + Sync {
    /// Why nothing may reach the network now (an offline switch), if so.
    fn network_blocked(&self) -> Option<String> {
        None
    }

    /// `plan` was permitted by policy and is about to be asked about, or to run. It is
    /// called again with the new plan when an approved call continues. An error refuses
    /// the call with this reason.
    fn planned(&self, ctx: &ToolContext, plan: &ToolPlan) -> Result<(), String>;

    /// The call now waits for the decision on `card`, bound to `fingerprint`. Keep both
    /// before returning: `approval.created` follows. An error withdraws the request.
    fn waiting(&self, card: &ApprovalCard, fingerprint: &str) -> Result<(), String>;

    /// The approval no longer waits: it was answered, or it expired or was withdrawn.
    /// Its event follows. An error for an approved call takes the approval back; other
    /// errors change nothing.
    fn settled(&self, record: &ApprovalRecord) -> Result<(), String>;
}

/// The conversation a call belongs to.
#[derive(Clone)]
pub struct Conversation {
    pub autonomy: Autonomy,
    /// The call's id in the conversation's stored messages; its events carry it.
    pub stored_call_id: String,
    /// Ask before this call even if neither policy nor [`Self::autonomy`] would.
    pub ask: bool,
    pub host: Arc<dyn ConversationHost>,
}

impl Conversation {
    pub fn new(
        autonomy: Autonomy,
        stored_call_id: impl Into<String>,
        host: Arc<dyn ConversationHost>,
    ) -> Self {
        Self {
            autonomy,
            stored_call_id: stored_call_id.into(),
            ask: false,
            host,
        }
    }

    pub fn asking(mut self, ask: bool) -> Self {
        self.ask = ask;
        self
    }
}

impl fmt::Debug for Conversation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Conversation")
            .field("autonomy", &self.autonomy)
            .field("stored_call_id", &self.stored_call_id)
            .field("ask", &self.ask)
            .finish_non_exhaustive()
    }
}

/// Summary of an approval of a conversation, wherever it is not encrypted.
pub(crate) const REVIEW: &str = "review native tool arguments";

/// Publishes one call's events with its stored id and without free text.
/// `process.output` was redacted by the launcher and is never stored; paths, counts,
/// rules, and exit codes pass unchanged.
pub(crate) struct PrivateEvents {
    events: Arc<dyn EventSink>,
    stored_call_id: String,
}

impl PrivateEvents {
    pub fn new(events: Arc<dyn EventSink>, stored_call_id: String) -> Self {
        Self {
            events,
            stored_call_id,
        }
    }
}

impl EventSink for PrivateEvents {
    fn emit(&self, scope: EventScope, mut event: EventKind) -> Result<Cursor, EventError> {
        let own = || Some(self.stored_call_id.clone());
        match &mut event {
            EventKind::ToolRequested {
                summary,
                stored_call_id,
                ..
            } => {
                *summary = "native tool arguments stored in encrypted history".into();
                *stored_call_id = own();
            }
            EventKind::ToolStarted { stored_call_id, .. } => *stored_call_id = own(),
            EventKind::ToolCompleted {
                summary,
                stored_call_id,
                ..
            } => {
                *summary = "native tool completed; output in encrypted history".into();
                *stored_call_id = own();
            }
            EventKind::ToolFailed {
                message,
                stored_call_id,
                ..
            } => {
                *message = "native tool failed; details in encrypted history".into();
                *stored_call_id = own();
            }
            EventKind::ToolDenied {
                reason,
                stored_call_id,
                ..
            } => {
                *reason = "native tool refused; details in encrypted history".into();
                *stored_call_id = own();
            }
            EventKind::ApprovalCreated {
                summary,
                stored_call_id,
                ..
            } => {
                *summary = REVIEW.into();
                *stored_call_id = own();
            }
            EventKind::ApprovalApproved { stored_call_id, .. }
            | EventKind::ApprovalExpired { stored_call_id, .. }
            | EventKind::ApprovalCancelled { stored_call_id, .. } => *stored_call_id = own(),
            EventKind::ApprovalDenied {
                reason,
                stored_call_id,
                ..
            }
            | EventKind::ApprovalRevoked {
                reason,
                stored_call_id,
                ..
            } => {
                *reason = None;
                *stored_call_id = own();
            }
            EventKind::ProcessStarted {
                command_summary, ..
            } => *command_summary = "native tool process".into(),
            _ => {}
        }
        self.events.emit(scope, event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aidex_core::EntityId;
    use aidex_events::{MemoryEventSink, RiskLevel};

    #[test]
    fn events_of_a_conversation_carry_its_call_id_and_no_details() {
        let events = Arc::new(MemoryEventSink::new());
        let private = PrivateEvents::new(events.clone(), "call_stored".into());
        let id = |text: &str| EntityId::new(text).unwrap();
        let details = || String::from("details");
        for event in [
            EventKind::ToolRequested {
                call_id: id("call"),
                tool_id: id("shell.exec"),
                summary: details(),
                risk: RiskLevel::High,
                stored_call_id: None,
            },
            EventKind::ToolStarted {
                call_id: id("call"),
                stored_call_id: None,
            },
            EventKind::ToolCompleted {
                call_id: id("call"),
                duration_ms: 1,
                summary: details(),
                stored_call_id: None,
            },
            EventKind::ToolFailed {
                call_id: id("call"),
                code: "conflict".into(),
                message: details(),
                stored_call_id: None,
            },
            EventKind::ToolDenied {
                call_id: id("call"),
                reason: details(),
                stored_call_id: None,
            },
            EventKind::ApprovalDenied {
                approval_id: id("approval"),
                reason: Some(details()),
                stored_call_id: None,
            },
        ] {
            private.emit(EventScope::global(), event).unwrap();
        }
        let started = EventKind::ProcessStarted {
            process_id: id("process"),
            command_summary: details(),
            sandbox_level: aidex_events::SandboxLevel::Brokered,
        };
        private.emit(EventScope::global(), started).unwrap();
        let published = events.events();
        assert_eq!(published.len(), 7);
        for envelope in &published {
            let text = serde_json::to_string(envelope).unwrap();
            assert!(!text.contains("details\""), "{text}");
        }
        for envelope in &published[..6] {
            let text = serde_json::to_string(envelope).unwrap();
            assert!(text.contains(r#""stored_call_id":"call_stored""#), "{text}");
        }
    }
}
