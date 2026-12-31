//! The tool calls of an external runtime in the conversation's history. They
//! are stored as those of a native model are: a reply with the call, then a
//! message with its result. A long result is shortened there, and all of it is
//! kept with the run.
use super::{Turn, event_id};
use crate::{NativeEngine, untrusted::bounded};
use aidex_core::EntityId;
use aidex_events::{EventKind, RiskLevel, ToolDetailPart, redact::redact_text};
use aidex_native_sessions::{
    Mode, Run, RuntimeToolStatus, ToolOutputRecord, add_call_result, call_holder,
};
use aidex_providers::{ChatMessage, Role, ToolCall};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
    time::Instant,
};

/// Most bytes of a result in the history: its first and its last part.
const RESULT_START: usize = 5 * 1024;
const RESULT_END: usize = 2 * 1024;
/// Most bytes the run keeps of one result, and of all of them, and most bytes
/// all runtime runs of a conversation keep: every change saves it whole.
const KEPT_BYTES: usize = 256 * 1024;
const RUN_KEPT_BYTES: usize = 2 * 1024 * 1024;
const SESSION_KEPT_BYTES: usize = 8 * 1024 * 1024;
/// Most bytes of the arguments of one call.
const ARGUMENT_BYTES: usize = 64 * 1024;
/// Most bytes of a tool's name.
const NAME_BYTES: usize = 128;
/// Most bytes of the calls in a transcript another runtime goes on with, and
/// of the arguments and the result of one of them.
const TEXT_BYTES: usize = 256 * 1024;
const TEXT_ARGUMENT_BYTES: usize = 1024;
const TEXT_RESULT_BYTES: usize = 4 * 1024;

/// How a result of a call that failed starts, and one the user did not allow.
/// Clients tell them by it.
const FAILED: &str = "Tool failed: ";
const DENIED: &str = "Tool execution denied by user.";
/// What stands around the number of bytes left out of a long result.
const LEFT_OUT: &str = "\n\n[";
const LEFT_OUT_HERE: &str = " bytes left out here]\n\n";
/// The end of a result the runtime did not report completely.
const CUT: &str = "\n[The runtime left out the rest of this result.]";
/// A call that has no result yet.
#[derive(Clone, Debug)]
pub(crate) struct OpenCall {
    /// Its id in the history and in events, since a runtime can use an id of
    /// its own twice.
    pub id: EntityId,
    pub begun: Instant,
    pub started: bool,
    /// The result, and whether the runtime left out some of it.
    pub result: Option<(String, bool)>,
}
/// The calls of a run by the runtime's own ids.
#[derive(Debug, Default)]
pub(crate) struct OpenCalls {
    /// Those without a result.
    open: HashMap<String, OpenCall>,
    ended: HashSet<String>,
}

/// The id of the call that is the run's `step`th step.
fn call_id(run: &str, step: u32, call: &str) -> Result<EntityId, String> {
    event_id("call", &format!("{run}:{step}:{call}"))
}
/// The name of `tool` in events: its own, where it can be an id.
fn tool_id(tool: &str) -> Result<EntityId, String> {
    match EntityId::new(tool) {
        Ok(id) if redact_text(tool) == tool => Ok(id),
        _ => event_id("tool", tool),
    }
}
/// A call without its arguments, which can follow.
fn begun(id: &EntityId, tool: &str) -> ToolCall {
    let name = redact_text(tool);
    ToolCall {
        id: id.as_str().into(),
        name: bounded(&name, NAME_BYTES).into(),
        arguments: "{}".into(),
        provider_metadata: None,
    }
}
/// The arguments in `text` as they are stored: JSON, with long texts in it
/// shortened when it is too much altogether.
fn arguments(text: &str) -> String {
    let given = serde_json::from_str::<Value>(text).ok();
    let mut text = redact_text(text);
    let mut value = serde_json::from_str::<Value>(&text).ok();
    if value.is_none()
        && let Some(given) = given
    {
        // What was redacted took a quote with it.
        let redacted = redacted(&given);
        text = redacted.to_string().into();
        value = Some(redacted);
    }
    let Some(value) = value else {
        return json!({"text": bounded(&text, ARGUMENT_BYTES / 2)}).to_string();
    };
    if text.len() <= ARGUMENT_BYTES {
        return text.into_owned();
    }
    [16 * 1024, 4 * 1024, 1024, 128]
        .into_iter()
        .map(|each| shortened(&value, each).to_string())
        .find(|text| text.len() <= ARGUMENT_BYTES)
        .unwrap_or_else(|| json!({"left_out": format!("{} bytes", text.len())}).to_string())
}
/// `value` with every text in it redacted on its own.
fn redacted(value: &Value) -> Value {
    match value {
        Value::String(text) => json!(redact_text(text)),
        Value::Array(items) => items.iter().map(redacted).collect(),
        Value::Object(object) => {
            let each = |(name, item): (&String, &Value)| {
                let named = item.as_str().map(|text| format!("{name}={text}"));
                let is_secret = named.is_some_and(|named| redact_text(&named) != named);
                let item = if is_secret {
                    json!("[REDACTED]")
                } else {
                    redacted(item)
                };
                (name.clone(), item)
            };
            Value::Object(object.iter().map(each).collect())
        }
        other => other.clone(),
    }
}
/// `value` with every text in it at most about `each` bytes long.
fn shortened(value: &Value, each: usize) -> Value {
    match value {
        Value::String(text) if text.len() > each => {
            let kept = bounded(text, each);
            json!(format!(
                "{kept} [{} bytes left out]",
                text.len() - kept.len()
            ))
        }
        Value::Array(items) => items.iter().map(|item| shortened(item, each)).collect(),
        Value::Object(object) => {
            let shorten = |(name, item): (&String, &Value)| (name.clone(), shortened(item, each));
            Value::Object(object.iter().map(shorten).collect())
        }
        other => other.clone(),
    }
}
/// The result of a call as the run keeps it.
fn result(text: &str, failed: bool, cut: bool) -> String {
    let text = redact_text(text);
    let cut = cut || text.len() > KEPT_BYTES;
    let text = bounded(&text, KEPT_BYTES);
    let mut result = String::new();
    if failed && !text.starts_with(FAILED) && !text.starts_with(DENIED) {
        result.push_str(FAILED);
    }
    result.push_str(text);
    if cut {
        result.push_str(CUT);
    }
    result
}
/// The result in the history when `whole` is too long for it: its start and
/// its end. What it says there is what a model reads too.
pub(crate) fn shortened_result(whole: &str) -> Option<String> {
    if whole.len() <= RESULT_START + RESULT_END {
        return None;
    }
    let start = bounded(whole, RESULT_START);
    let mut end = whole.len() - RESULT_END;
    while !whole.is_char_boundary(end) {
        end += 1;
    }
    let left_out = end - start.len();
    let end = &whole[end..];
    Some(format!("{start}{LEFT_OUT}{left_out}{LEFT_OUT_HERE}{end}"))
}
/// Whether `content` is a result that [`shortened_result`] made shorter.
fn is_shortened(content: &str) -> bool {
    // Neither part is cut within a character, which has at most four bytes.
    let is_part = |part: &str, most: usize| (most - 3..=most).contains(&part.len());
    let parts = |(at, _): (usize, &str)| {
        let rest = &content[at + LEFT_OUT.len()..];
        let (bytes, end) = rest.split_once(LEFT_OUT_HERE)?;
        let is_number = !bytes.is_empty() && bytes.bytes().all(|byte| byte.is_ascii_digit());
        Some(is_number && is_part(&content[..at], RESULT_START) && is_part(end, RESULT_END))
    };
    content
        .match_indices(LEFT_OUT)
        .filter_map(parts)
        .any(|is_it| is_it)
}
/// Whether nothing is missing in the result of a runtime's call: in `content` as
/// the run kept it, or, when it kept none, as it is in the history. The text says
/// it: the conversation can have another runtime by now, or be a copy.
pub(crate) fn is_whole(content: &str, kept: bool) -> bool {
    !content.ends_with(CUT) && (kept || !is_shortened(content))
}

/// Put `call` into the reply at the end of `messages`, which says `text` before
/// it. After a result, or when that reply has a call before the text, a new one
/// begins. Returns where it is.
fn add_call(messages: &mut Vec<ChatMessage>, call: ToolCall, text: &str) -> usize {
    let open = |message: &ChatMessage| {
        message.role == Role::Assistant && (message.tool_calls.is_empty() || text.is_empty())
    };
    if !messages.last().is_some_and(open) {
        messages.push(ChatMessage::assistant(""));
    }
    let at = messages.len() - 1;
    let reply = &mut messages[at];
    if reply.tool_calls.is_empty() {
        reply.content = text.into();
    }
    reply.tool_calls.push(call);
    at
}
/// What a completed turn said after its last call. `whole` is all of its text
/// or only that of its last message, `turn` its messages so far, and `streamed`
/// the text since the last call.
pub(super) fn last_text<'a>(whole: &'a str, turn: &'a [ChatMessage], streamed: &'a str) -> &'a str {
    let of_turn = turn.iter().rposition(|m| m.role == Role::User);
    let earlier: Vec<_> = turn[of_turn.map_or(0, |at| at + 1)..]
        .iter()
        .filter(|m| m.role == Role::Assistant)
        .map(|m| m.content.trim())
        .filter(|text| !text.is_empty())
        .collect();
    let Some(last) = earlier.last() else {
        return whole;
    };
    let rest = earlier
        .iter()
        .try_fold(whole, |rest, text| rest.trim_start().strip_prefix(*text));
    match rest {
        Some(rest) => rest.trim_start(),
        None if whole.trim_start().starts_with(streamed) && !streamed.is_empty() => whole,
        None if !streamed.is_empty() => streamed,
        None if whole.trim() == *last => "",
        None => whole,
    }
}
/// Describe the calls in `messages` in their text, for a runtime that reads
/// nothing else of them. The newest are described best.
pub(crate) fn as_text(messages: &mut [ChatMessage]) {
    let mut left = TEXT_BYTES;
    let mut keep = |text: &str, most: usize| {
        let kept = bounded(text, most.min(left)).to_owned();
        left -= kept.len();
        let cut = if kept.len() < text.len() {
            " […]"
        } else {
            ""
        };
        format!("{kept}{cut}")
    };
    for message in messages.iter_mut().rev() {
        if message.role == Role::Tool {
            message.content = keep(&message.content, TEXT_RESULT_BYTES);
        }
        for call in &message.tool_calls {
            let arguments = keep(&call.arguments, TEXT_ARGUMENT_BYTES);
            let start = if message.content.is_empty() { "" } else { "\n" };
            let _ = write!(
                message.content,
                "{start}[Used the tool {} with {arguments}]",
                call.name
            );
        }
    }
}

impl NativeEngine {
    /// The runtime said how far one of its calls is.
    pub(super) fn tool_progress(
        &self,
        turn: &mut Turn,
        call: &str,
        tool: &str,
        status: RuntimeToolStatus,
        summary: &str,
    ) -> Result<(), String> {
        if turn.paused || turn.request.mode != Mode::Agent {
            return Err("runtime attempted tool execution outside an active agent scope".into());
        }
        let ends = matches!(
            status,
            RuntimeToolStatus::Completed | RuntimeToolStatus::Failed
        );
        let (known, ended) = self
            .with_turn(&turn.run.id, |live| {
                let known = live.calls.open.get(call).cloned();
                (known, live.calls.ended.contains(call))
            })
            .ok_or("run is no longer active")?;
        let mut open = match known {
            Some(open) => open,
            None if ends && ended => return Ok(()),
            None => self.open_call(turn, call, tool)?,
        };
        let session = turn.run.session_id.as_str();
        if status != RuntimeToolStatus::Requested && !open.started {
            open.started = true;
            self.with_turn(&turn.run.id, |live| {
                if let Some(open) = live.calls.open.get_mut(call) {
                    open.started = true;
                }
            });
            self.emit(
                session,
                EventKind::ToolStarted {
                    call_id: open.id.clone(),
                    stored_call_id: Some(open.id.as_str().into()),
                },
            );
        }
        if ends {
            let failed = status == RuntimeToolStatus::Failed;
            let (text, cut) = open.result.take().unwrap_or((summary.into(), false));
            self.end_call(turn, call, &open, &result(&text, failed, cut))?;
            let stored_call_id = Some(open.id.as_str().into());
            let kind = if failed {
                EventKind::ToolFailed {
                    call_id: open.id,
                    code: "external_tool_failed".into(),
                    message: "external runtime tool failed; details in encrypted run history"
                        .into(),
                    stored_call_id,
                }
            } else {
                EventKind::ToolCompleted {
                    call_id: open.id,
                    duration_ms: open
                        .begun
                        .elapsed()
                        .as_millis()
                        .try_into()
                        .unwrap_or(u64::MAX),
                    summary: "external runtime tool completed".into(),
                    stored_call_id,
                }
            };
            self.emit(session, kind);
        }
        Ok(())
    }
    /// The `arguments` of a request to run a tool, and the call it is about.
    /// Where they name an open call as the runtime does, with a
    /// `tool_call_id`, they name it as the history does afterwards.
    pub(super) fn about_call(&self, run: &str, arguments: &Value) -> (Value, Option<String>) {
        let mut arguments = arguments.clone();
        let id = arguments["tool_call_id"].as_str().and_then(|named| {
            let open = self.with_turn(run, |live| {
                let is_it = |open: &&OpenCall| open.id.as_str() == named;
                let own = live.calls.open.get(named);
                own.or_else(|| live.calls.open.values().find(is_it))
                    .map(|open| open.id.as_str().to_owned())
            });
            open.flatten()
        });
        if let Some(id) = &id {
            arguments["tool_call_id"] = json!(id);
        }
        (arguments, id)
    }
    /// Save a new call after what the turn said before it. It is one step.
    fn open_call(&self, turn: &mut Turn, call: &str, tool: &str) -> Result<OpenCall, String> {
        let session = turn.run.session_id.as_str();
        let id = self.store.update(session, |s| {
            turn.write_partial(s);
            let maximum = s.configuration.max_steps;
            let run = turn.active_in(&mut s.runs)?;
            if run.steps >= maximum {
                return Err("runtime step budget exhausted".into());
            }
            run.steps += 1;
            let id = call_id(&run.id, run.steps, call)?;
            add_call(&mut run.transcript, begun(&id, tool), &turn.partial);
            if turn.is_root() {
                add_call(&mut s.messages, begun(&id, tool), &turn.partial);
            }
            Ok(id)
        })?;
        turn.reply_ended();
        turn.called = true;
        let open = OpenCall {
            id: id.clone(),
            begun: Instant::now(),
            started: false,
            result: None,
        };
        self.with_turn(&turn.run.id, |live| {
            live.calls.open.insert(call.into(), open.clone());
        });
        self.emit(
            session,
            EventKind::ToolRequested {
                stored_call_id: Some(id.as_str().into()),
                call_id: id,
                tool_id: tool_id(tool)?,
                summary: "external runtime tool requested".into(),
                risk: RiskLevel::Medium,
            },
        );
        Ok(open)
    }
    /// Save the result of a call, which `whole` is.
    fn end_call(
        &self,
        turn: &mut Turn,
        call: &str,
        open: &OpenCall,
        whole: &str,
    ) -> Result<(), String> {
        let id = open.id.as_str();
        self.store.update(&turn.run.session_id, |s| {
            let short = shortened_result(whole);
            let stored = short.as_deref().unwrap_or(whole);
            let run = turn.active_in(&mut s.runs)?;
            add_call_result(&mut run.transcript, id, stored);
            let at = turn.is_root().then(|| s.add_call_result(id, stored));
            if let Some(at) = at {
                turn.index = turn.index.map(|index| index + usize::from(index >= at));
            }
            let run = turn.active_in(&mut s.runs)?;
            let kept: usize = run.tool_outputs.iter().map(|kept| kept.output.len()).sum();
            if short.is_some() && kept + whole.len() <= RUN_KEPT_BYTES {
                run.tool_outputs.push(ToolOutputRecord {
                    call_id: id.into(),
                    output: whole.into(),
                    message_index: at,
                    external: true,
                });
                drop_oldest(&mut s.runs);
            }
            Ok(())
        })?;
        self.with_turn(&turn.run.id, |live| {
            live.calls.open.remove(call);
            live.calls.ended.insert(call.into());
        });
        Ok(())
    }
    /// The runtime gave a text of one of its calls. Returns the call's id in
    /// events and in the history, unless the runtime did not say before that it
    /// makes the call.
    pub(super) fn note_detail(
        &self,
        turn: &Turn,
        call: &str,
        part: ToolDetailPart,
        text: &str,
        cut: bool,
    ) -> Result<Option<EntityId>, String> {
        let known = self.with_turn(&turn.run.id, |live| {
            let open = live.calls.open.get_mut(call)?;
            if part == ToolDetailPart::Result {
                // Redacted when it is saved, so not cut within a credential.
                let most = 2 * KEPT_BYTES;
                open.result = Some((bounded(text, most).into(), cut || text.len() > most));
            }
            Some(open.id.clone())
        });
        let Some(id) = known.flatten() else {
            return Ok(None);
        };
        if part == ToolDetailPart::Arguments {
            let given = arguments(text);
            self.store.update(&turn.run.session_id, |s| {
                let run = turn.active_in(&mut s.runs)?;
                set_arguments(&mut run.transcript, id.as_str(), &given);
                if turn.is_root() {
                    set_arguments(&mut s.messages, id.as_str(), &given);
                }
                Ok(())
            })?;
        }
        Ok(Some(id))
    }
}
/// Keep no more whole results of runtimes than a conversation can have. The
/// history still has the start and the end of those that go. What AiDEX's own
/// tools returned stays.
fn drop_oldest(runs: &mut [Run]) {
    let kept = runs.iter().flat_map(|run| &run.tool_outputs);
    let kept = kept.filter(|kept| kept.external);
    let kept: usize = kept.map(|kept| kept.output.len()).sum();
    let mut over = kept.saturating_sub(SESSION_KEPT_BYTES);
    for run in runs {
        if over == 0 {
            return;
        }
        run.tool_outputs.retain(|kept| {
            let goes = kept.external && over > 0;
            if goes {
                over = over.saturating_sub(kept.output.len());
            }
            !goes
        });
    }
}
fn set_arguments(messages: &mut [ChatMessage], id: &str, arguments: &str) {
    let holder = call_holder(messages, id).map(|at| &mut messages[at].tool_calls);
    for call in holder.into_iter().flatten().filter(|call| call.id == id) {
        call.arguments = arguments.into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn call(id: &str) -> ToolCall {
        begun(&EntityId::new(id).unwrap(), "bash")
    }
    fn shape(messages: &[ChatMessage]) -> Vec<String> {
        let ids = |m: &ChatMessage| {
            m.tool_calls
                .iter()
                .map(|c| c.id.clone())
                .collect::<Vec<_>>()
        };
        messages
            .iter()
            .map(|m| match m.role {
                Role::Tool => format!("{}={}", m.tool_call_id.as_deref().unwrap(), m.content),
                role => format!("{} {}{:?}", role.as_str(), m.content, ids(m)),
            })
            .collect()
    }
    #[test]
    fn calls_and_results_are_stored_as_those_of_a_native_model() {
        let mut messages = vec![ChatMessage::user("go"), ChatMessage::assistant("")];
        assert_eq!(add_call(&mut messages, call("a"), "I look."), 1);
        assert_eq!(add_call(&mut messages, call("b"), ""), 1);
        // The second one ends first, and more text came before the first ended.
        assert_eq!(add_call_result(&mut messages, "b", "2"), 2);
        messages.push(ChatMessage::assistant("Meanwhile."));
        assert_eq!(add_call_result(&mut messages, "a", "1"), 3);
        assert_eq!(add_call(&mut messages, call("c"), "Meanwhile."), 4);
        assert_eq!(add_call_result(&mut messages, "c", "3"), 5);
        // Nothing was said before the next one, and something before the last.
        assert_eq!(add_call(&mut messages, call("d"), ""), 6);
        assert_eq!(add_call(&mut messages, call("e"), "And"), 7);
        assert_eq!(
            shape(&messages),
            [
                "user go[]",
                r#"assistant I look.["a", "b"]"#,
                "b=2",
                "a=1",
                r#"assistant Meanwhile.["c"]"#,
                "c=3",
                r#"assistant ["d"]"#,
                r#"assistant And["e"]"#,
            ]
        );
    }
    #[test]
    fn the_last_text_is_what_follows_the_last_call() {
        let mut turn = vec![
            ChatMessage::user("go"),
            ChatMessage::assistant("One."),
            ChatMessage::tool_result("a", "1"),
            ChatMessage::assistant(""),
            ChatMessage::tool_result("b", "2"),
            ChatMessage::assistant("\n\nTwo."),
        ];
        for (whole, streamed, expected) in [
            ("One.\n\nTwo.\n\nThree.", "Three.", "Three."),
            ("One.\n\nTwo.\n\nThree.", "", "Three."),
            ("One.\n\nTwo.", "", ""),
            // Only the last message, streamed or not.
            ("Three.", "Three", "Three."),
            ("Three.", "", "Three."),
            // The earlier texts were put together in some other way.
            ("One. Three.", "Three.", "Three."),
            ("Two.", "", ""),
        ] {
            assert_eq!(last_text(whole, &turn, streamed), expected, "{whole}");
        }
        turn.push(ChatMessage::user("and"));
        assert_eq!(last_text("Four.", &turn, "Fo"), "Four.");
    }
    #[test]
    fn a_long_result_keeps_its_start_and_its_end() {
        assert_eq!(shortened_result(&"x".repeat(7 * 1024)), None);
        let long = format!("first {} last", "ü".repeat(20 * 1024));
        let short = shortened_result(&long).unwrap();
        assert!(short.starts_with("first ") && short.ends_with(" last"));
        assert!(short.len() < 8 * 1024 && short.contains("bytes left out"));
        assert_eq!(result("no", true, false), "Tool failed: no");
        assert_eq!(result(DENIED, true, false), DENIED);
        assert!(is_whole(&result("all", false, false), false));
        assert!(!is_whole(&result("some", false, true), true));
        // Kept by the run it is whole; the history alone has not all of it.
        assert!(is_whole(&long, true) && !is_whole(&short, false));
        // One of AiDEX's own tools is stored whole, however long it is.
        assert!(is_whole(&long, false));
        assert!(is_whole(
            &format!("{long}\n\n[7 bytes left out here]\n\n"),
            false
        ));
        let huge = result(&"x".repeat(KEPT_BYTES + 1), false, false);
        assert!(huge.len() < KEPT_BYTES + 100 && !is_whole(&huge, true));
    }
    #[test]
    fn a_conversation_forgets_the_oldest_whole_results_of_its_runtimes() {
        let of_runtime = |call: &str, n: usize| ToolOutputRecord {
            call_id: call.into(),
            output: "z".repeat(n * 1024 * 1024),
            message_index: None,
            external: true,
        };
        let own = ToolOutputRecord {
            external: false,
            ..of_runtime("own", 9)
        };
        // Changing the settings of a conversation takes the references of its runs.
        let run = |kept: Vec<ToolOutputRecord>| -> Run {
            let mut run: Run = serde_json::from_value(serde_json::json!({
                "id": "run_1", "session_id": "session_1", "parent_run_id": null,
                "status": "completed", "steps": 0, "error": null, "created_at": 0,
                "updated_at": 0, "transcript": [], "pending_calls": [],
            }))
            .unwrap();
            run.tool_outputs = kept;
            run
        };
        let mut runs = [
            run(vec![of_runtime("a", 1), own, of_runtime("b", 1)]),
            run(vec![]),
            run(vec![of_runtime("c", 2)]),
            run(vec![of_runtime("d", 4)]),
        ];
        let mut after = |call: &str, n: usize| {
            runs[3].tool_outputs.push(of_runtime(call, n));
            drop_oldest(&mut runs);
            let kept = runs.iter().flat_map(|run| &run.tool_outputs);
            let kept: Vec<_> = kept.map(|kept| kept.call_id.as_str()).collect();
            kept.join(" ")
        };
        assert_eq!(after("-", 0), "a own b c d -");
        assert_eq!(after("e", 1), "own b c d - e");
        assert_eq!(after("f", 2), "own d - e f");
    }
    #[test]
    fn arguments_stay_json_without_their_credentials() {
        // Assembled here so that no credential-shaped literal is in the source.
        let secret = format!("ghp_{}", "FAKE0fake1".repeat(4));
        for given in [
            json!({"command": format!("API_KEY={secret} make"), "timeout": 5}),
            json!({"command": format!("curl -H 'Authorization: Bearer {secret}'"), "timeout": 5}),
            json!({"env": {"password": "hunter2hunter2"}, "command": secret, "timeout": 5}),
        ] {
            let stored = arguments(&given.to_string());
            assert!(
                !stored.contains("FAKE0") && !stored.contains("hunter2"),
                "{stored}"
            );
            let stored: Value = serde_json::from_str(&stored).unwrap();
            assert_eq!(stored["timeout"], 5, "{stored}");
        }
    }
    #[test]
    fn long_arguments_stay_json() {
        let short = r#"{"command":"ls"}"#;
        assert_eq!(arguments(short), short);
        let long = json!({"path":"a.txt","content":"x".repeat(200_000)}).to_string();
        let stored: Value = serde_json::from_str(&arguments(&long)).unwrap();
        assert_eq!(stored["path"], "a.txt");
        let content = stored["content"].as_str().unwrap();
        assert!(content.starts_with("xxx") && content.ends_with("bytes left out]"));
        let many = json!(vec!["y"; 100_000]).to_string();
        for text in [many.as_str(), "not json"] {
            let stored = arguments(text);
            assert!(stored.len() <= ARGUMENT_BYTES);
            assert!(serde_json::from_str::<Value>(&stored).unwrap().is_object());
        }
    }
    #[test]
    fn a_transcript_names_the_calls_and_stays_small() {
        let mut messages = vec![];
        for index in 0..500 {
            let mut call = call(&format!("c{index}"));
            call.arguments = json!({"command": format!("make {index}")}).to_string();
            add_call(&mut messages, call, "Next.");
            let output = format!("{index} {}", "x".repeat(8 * 1024));
            add_call_result(&mut messages, &format!("c{index}"), &output);
        }
        as_text(&mut messages);
        let bytes: usize = messages.iter().map(|m| m.content.len()).sum();
        assert!(bytes < 300 * 1024, "{bytes}");
        assert_eq!(messages[0].content, "Next.\n[Used the tool bash with  […]]");
        assert_eq!(
            messages[998].content,
            "Next.\n[Used the tool bash with {\"command\":\"make 499\"}]"
        );
        assert!(messages[999].content.starts_with("499 xxx"));
    }
}
