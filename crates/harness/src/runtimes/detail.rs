//! Live details an external runtime reports about its turn, as the events
//! clients see. They are bounded and redacted here and by the event log, and
//! are never stored; `tools` keeps the calls themselves in the history.
use super::event_id;
use aidex_core::EntityId;
use aidex_events::{
    EventKind, Question, QuestionStatus, TodoItem, TodoPhase, ToolDetailPart,
    redact::{MAX_TEXT_BYTES, redact_text, truncate_text},
};
use aidex_native_sessions::RuntimeEvent;

/// Most bytes of one `tool.detail` text, below the 16 KiB at which the event
/// log cuts any text itself.
const TEXT_BYTES: usize = 15 * 1024;
/// Most todo items, and most messages of each queue, in one event.
const LIST_ITEMS: usize = 100;
/// Most bytes of one text in those lists.
const LIST_TEXT_BYTES: usize = 1024;
/// Most bytes of the waiting messages in one event, both queues together.
const QUEUE_BYTES: usize = 32 * 1024;
/// Most bytes of the questions of one request. They are refused rather than
/// cut, as is a single text the event log would cut: the user cannot answer
/// what is not shown.
const QUESTION_BYTES: usize = 64 * 1024;

/// The live event for `event` of run `run`, or `None` for an event that is not
/// a live detail.
pub(super) fn live_detail(
    run: &EntityId,
    event: &RuntimeEvent,
) -> Result<Option<EventKind>, String> {
    let agent_id = run.clone();
    Ok(Some(match event {
        RuntimeEvent::ThinkingDelta { text } => EventKind::AgentThinkingDelta {
            agent_id,
            text: text.clone(),
        },
        RuntimeEvent::ToolDetail {
            call_id,
            part,
            text,
            truncated,
        } => {
            let (text, cut) = tool_text(*part, text);
            // The harness puts the id of a call it knows in both places.
            EventKind::ToolDetail {
                call_id: event_id("call", call_id)?,
                stored_call_id: None,
                part: *part,
                text,
                truncated: *truncated || cut,
            }
        }
        RuntimeEvent::Usage { usage } => EventKind::AgentUsage {
            agent_id,
            usage: *usage,
        },
        RuntimeEvent::Todos { phases } => EventKind::AgentTodos {
            agent_id,
            phases: bounded_todos(phases),
        },
        RuntimeEvent::Subagent {
            id,
            name,
            status,
            description,
            current_tool,
            tool_calls,
            tokens,
        } => EventKind::AgentSubagent {
            agent_id,
            subagent_id: event_id("subagent", id)?,
            name: name.clone(),
            status: *status,
            description: description.clone(),
            current_tool: current_tool.clone(),
            tool_calls: *tool_calls,
            tokens: *tokens,
        },
        RuntimeEvent::Queue { steering, queued } => {
            let (steering, queued) = bounded_queue(steering, queued);
            EventKind::AgentQueue {
                agent_id,
                steering,
                queued,
            }
        }
        RuntimeEvent::Question {
            request_id,
            status,
            questions,
        } => EventKind::AgentQuestion {
            agent_id,
            request_id: request_id.clone(),
            status: *status,
            questions: open_questions(*status, questions)?,
        },
        RuntimeEvent::Notice {
            level,
            message,
            source,
        } => EventKind::AgentNotice {
            agent_id,
            level: *level,
            message: message.clone(),
            source: source.clone(),
        },
        RuntimeEvent::SessionStarted { .. }
        | RuntimeEvent::TextDelta { .. }
        | RuntimeEvent::UserMessage { .. }
        | RuntimeEvent::ToolProgress { .. }
        | RuntimeEvent::ApprovalRequest { .. }
        | RuntimeEvent::ModelRefused { .. } => return Ok(None),
    }))
}

/// `text` within [`TEXT_BYTES`], and whether that cut it: output keeps its end,
/// where a running call prints, and the rest its start. Redacted before it is
/// cut, so no part of a credential is left that is not recognised any more.
fn tool_text(part: ToolDetailPart, text: &str) -> (String, bool) {
    let text = redact_text(text);
    if text.len() <= TEXT_BYTES {
        return (text.into_owned(), false);
    }
    let kept = match part {
        ToolDetailPart::Output => {
            let mut start = text.len() - TEXT_BYTES;
            while !text.is_char_boundary(start) {
                start += 1;
            }
            &text[start..]
        }
        ToolDetailPart::Arguments | ToolDetailPart::Result => {
            crate::untrusted::bounded(&text, TEXT_BYTES)
        }
    };
    (kept.to_owned(), true)
}

fn bounded_text(text: &str, bytes: usize) -> String {
    truncate_text(&redact_text(text), bytes).into_owned()
}

/// Both queues within [`QUEUE_BYTES`]. A client takes a message that is gone
/// from its queue for one the agent took up, so a long queue shows less of each
/// message instead of fewer messages.
fn bounded_queue(steering: &[String], queued: &[String]) -> (Vec<String>, Vec<String>) {
    let items = steering.len().min(LIST_ITEMS) + queued.len().min(LIST_ITEMS);
    let each = LIST_TEXT_BYTES.min(QUEUE_BYTES / items.max(1));
    let bounded = |messages: &[String]| {
        let shown = messages.iter().take(LIST_ITEMS);
        shown.map(|message| bounded_text(message, each)).collect()
    };
    (bounded(steering), bounded(queued))
}

/// The first [`LIST_ITEMS`] items with the phases that hold them.
fn bounded_todos(phases: &[TodoPhase]) -> Vec<TodoPhase> {
    let mut left = LIST_ITEMS;
    let mut kept = Vec::new();
    for phase in phases.iter().take(LIST_ITEMS) {
        if left == 0 {
            break;
        }
        let items: Vec<_> = phase
            .items
            .iter()
            .take(left)
            .map(|item| TodoItem {
                text: bounded_text(&item.text, LIST_TEXT_BYTES),
                status: item.status,
            })
            .collect();
        left -= items.len();
        kept.push(TodoPhase {
            name: bounded_text(&phase.name, LIST_TEXT_BYTES),
            items,
        });
    }
    kept
}

/// The questions while they are open, none afterwards.
fn open_questions(status: QuestionStatus, questions: &[Question]) -> Result<Vec<Question>, String> {
    if status != QuestionStatus::Asked {
        return Ok(Vec::new());
    }
    let bytes = serde_json::to_string(questions)
        .map_err(|error| error.to_string())?
        .len();
    let whole = questions
        .iter()
        .flat_map(question_texts)
        .all(|text| text.len() <= MAX_TEXT_BYTES);
    if questions.is_empty() || bytes > QUESTION_BYTES || !whole {
        return Err("runtime asked no question or more than fits one request".into());
    }
    Ok(questions.to_vec())
}

fn question_texts(question: &Question) -> impl Iterator<Item = &String> {
    let options = question
        .options
        .iter()
        .flat_map(|option| std::iter::once(&option.label).chain(&option.description));
    [&question.id, &question.text].into_iter().chain(options)
}
