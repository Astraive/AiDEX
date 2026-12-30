//! What OMP reports of a turn beside its text: reasoning, the tool calls with
//! what they print, the task list, its own subagents, usage, and what it does
//! about a full context or a model that does not answer.
//!
//! Frames are another program's words. One that lacks something, or that
//! AiDEX does not know, reports nothing and never ends the turn. What a
//! provider said is not passed on, because it can repeat a credential.
use aidex_events::{
    NoticeLevel, SubagentStatus, TodoItem, TodoPhase, TodoStatus, TokenUsage, ToolDetailPart,
    redact_text,
};
use aidex_native_sessions::{RuntimeEvent, RuntimeToolStatus};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// OMP repeats all a call printed up to twenty times a second. So much of it is
/// passed on.
const OUTPUT_EVERY: Duration = Duration::from_millis(250);
const DOLLAR: f64 = 1_000_000.0;

#[derive(Default)]
pub(crate) struct Details {
    /// The tokens the model's context can hold.
    pub window: Option<u64>,
    usage: TokenUsage,
    /// The turn has reasoned before, so more of it starts a paragraph.
    thought: bool,
    apart: bool,
    /// The running calls that print.
    printing: BTreeMap<String, Printing>,
    agents: BTreeMap<String, Agent>,
}
struct Printing {
    shown: Instant,
    /// What it printed since then.
    waits: Option<RuntimeEvent>,
}
#[derive(Clone, PartialEq)]
struct Agent {
    name: String,
    status: SubagentStatus,
    description: Option<String>,
    current_tool: Option<String>,
    tool_calls: Option<u64>,
    tokens: Option<u64>,
}
impl Details {
    /// A turn begins.
    pub fn begin(&mut self) {
        *self = Self {
            window: self.window,
            ..Self::default()
        };
    }
    /// What `frame` reports.
    pub fn read(&mut self, frame: &Value) -> Vec<RuntimeEvent> {
        let Some(kind) = frame["type"].as_str() else {
            return vec![];
        };
        match kind {
            "message_update" => self.thinking(&frame["assistantMessageEvent"]),
            "message_end" => self.used(&frame["message"]),
            "tool_execution_start" | "tool_execution_update" | "tool_execution_end" => {
                self.tool(kind, frame)
            }
            "todo_auto_clear" => vec![RuntimeEvent::Todos { phases: vec![] }],
            "subagent_lifecycle" => self.agent(&frame["payload"]),
            "subagent_progress" => self.agent_works(&frame["payload"]),
            _ => notice(kind, frame).into_iter().collect(),
        }
    }
    /// What calls printed that was held back and is due now.
    pub fn due(&mut self) -> Vec<RuntimeEvent> {
        let due = self.printing.values_mut().filter(|printing| {
            printing.waits.is_some() && printing.shown.elapsed() >= OUTPUT_EVERY
        });
        due.filter_map(|printing| {
            printing.shown = Instant::now();
            printing.waits.take()
        })
        .collect()
    }
    fn thinking(&mut self, event: &Value) -> Vec<RuntimeEvent> {
        match event["type"].as_str() {
            Some("thinking_start") => self.apart = self.thought,
            Some("thinking_delta") => {
                if let Some(delta) = event["delta"].as_str().filter(|delta| !delta.is_empty()) {
                    self.thought = true;
                    let gap = if std::mem::take(&mut self.apart) {
                        "\n\n"
                    } else {
                        ""
                    };
                    return vec![RuntimeEvent::ThinkingDelta {
                        text: format!("{gap}{}", redact_text(delta)),
                    }];
                }
            }
            _ => {}
        }
        vec![]
    }
    /// Each reply of the model has its own usage. The turn's is their sum,
    /// while the context holds what the last of them says.
    fn used(&mut self, message: &Value) -> Vec<RuntimeEvent> {
        let usage = &message["usage"];
        if message["role"] != "assistant" || !usage.is_object() {
            return vec![];
        }
        let add = |sum: &mut Option<u64>, name: &str| {
            if let Some(more) = usage[name].as_u64() {
                *sum = Some(sum.unwrap_or(0).saturating_add(more));
            }
        };
        add(&mut self.usage.input_tokens, "input");
        add(&mut self.usage.output_tokens, "output");
        add(&mut self.usage.cache_read_tokens, "cacheRead");
        add(&mut self.usage.cache_write_tokens, "cacheWrite");
        // OMP says 0 when it does not know the price.
        if let Some(cost) = usage["cost"]["total"].as_f64().filter(|cost| *cost > 0.0) {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let cost = (cost * DOLLAR).round() as u64;
            let sum = self.usage.cost_micro_usd.unwrap_or(0);
            self.usage.cost_micro_usd = Some(sum.saturating_add(cost));
        }
        // It is 0 when the model gave no reply.
        let tokens = |name: &str| usage[name].as_u64().filter(|tokens| *tokens > 0);
        let context = tokens("contextTokens").or_else(|| tokens("totalTokens"));
        self.usage.context_tokens = context.or(self.usage.context_tokens);
        self.usage.context_window = self.window;
        vec![RuntimeEvent::Usage { usage: self.usage }]
    }
    fn tool(&mut self, kind: &str, frame: &Value) -> Vec<RuntimeEvent> {
        let Some(id) = frame["toolCallId"].as_str().filter(|id| !id.is_empty()) else {
            return vec![];
        };
        let detail = |part, text, truncated| RuntimeEvent::ToolDetail {
            call_id: id.into(),
            part,
            text,
            truncated,
        };
        let name = frame["toolName"].as_str().unwrap_or("external_tool");
        let progress = |status| RuntimeEvent::ToolProgress {
            call_id: id.into(),
            tool_name: redact_text(name).into_owned(),
            status,
            summary: "Vendor-owned tool activity".into(),
        };
        match kind {
            "tool_execution_start" => {
                self.printing.remove(id);
                let mut events = vec![progress(RuntimeToolStatus::Started)];
                if !frame["args"].is_null() {
                    let arguments = frame["args"].to_string();
                    events.push(detail(ToolDetailPart::Arguments, arguments, false));
                }
                events
            }
            "tool_execution_update" => {
                let Some((text, cut)) = printed(&frame["partialResult"]) else {
                    return vec![];
                };
                if text.is_empty() {
                    return vec![];
                }
                let event = detail(ToolDetailPart::Output, text, cut);
                match self.printing.get_mut(id) {
                    Some(printing) if printing.shown.elapsed() < OUTPUT_EVERY => {
                        printing.waits = Some(event);
                        vec![]
                    }
                    _ => {
                        let printing = Printing {
                            shown: Instant::now(),
                            waits: None,
                        };
                        self.printing.insert(id.into(), printing);
                        vec![event]
                    }
                }
            }
            _ => {
                self.printing.remove(id);
                let mut events = vec![];
                // The result belongs to a call that has not ended.
                if let Some((text, cut)) = printed(&frame["result"]) {
                    events.push(detail(ToolDetailPart::Result, text, cut));
                }
                events.push(progress(if frame["isError"] == true {
                    RuntimeToolStatus::Failed
                } else {
                    RuntimeToolStatus::Completed
                }));
                if name == "todo" {
                    events.extend(todos(&frame["result"]["details"]["phases"]));
                }
                events
            }
        }
    }
    /// A subagent started or ended.
    fn agent(&mut self, payload: &Value) -> Vec<RuntimeEvent> {
        let Some((id, status)) = payload["id"].as_str().zip(agent_status(payload)) else {
            return vec![];
        };
        let before = self.agents.get(id);
        let agent = Agent {
            name: agent_name(payload),
            status,
            description: described(payload)
                .or_else(|| before.and_then(|before| before.description.clone())),
            current_tool: None,
            tool_calls: before.and_then(|before| before.tool_calls),
            tokens: before.and_then(|before| before.tokens),
        };
        self.changed(id, agent)
    }
    /// How far a subagent is. OMP says so often, mostly nothing new.
    fn agent_works(&mut self, payload: &Value) -> Vec<RuntimeEvent> {
        let progress = &payload["progress"];
        let Some((id, status)) = progress["id"].as_str().zip(agent_status(progress)) else {
            return vec![];
        };
        // Late news of one that ended.
        if self.agents.get(id).is_some_and(|agent| over(agent.status)) && !over(status) {
            return vec![];
        }
        let tool = progress["currentTool"].as_str();
        let agent = Agent {
            name: agent_name(progress),
            status,
            description: described(progress).or_else(|| {
                let before = self.agents.get(id)?;
                before.description.clone()
            }),
            current_tool: tool.filter(|_| !over(status)).map(str::to_owned),
            tool_calls: progress["toolCount"].as_u64(),
            tokens: progress["tokens"].as_u64(),
        };
        self.changed(id, agent)
    }
    fn changed(&mut self, id: &str, agent: Agent) -> Vec<RuntimeEvent> {
        if self.agents.get(id) == Some(&agent) {
            return vec![];
        }
        self.agents.insert(id.into(), agent.clone());
        vec![RuntimeEvent::Subagent {
            id: id.into(),
            name: agent.name,
            status: agent.status,
            description: agent.description,
            current_tool: agent.current_tool,
            tool_calls: agent.tool_calls,
            tokens: agent.tokens,
        }]
    }
}

/// The text of a tool's result, and whether OMP says that it left out some of
/// it. `None` when this is no result.
fn printed(result: &Value) -> Option<(String, bool)> {
    let parts = result["content"].as_array()?.iter().filter_map(|part| {
        match part["type"].as_str()? {
            "text" => part["text"].as_str(),
            // Nobody can read the bytes of one.
            "image" => Some("[image]"),
            _ => None,
        }
    });
    let text = parts.collect::<Vec<_>>().join("\n");
    Some((text, result["details"]["meta"]["truncation"].is_object()))
}
fn todos(phases: &Value) -> Option<RuntimeEvent> {
    let phases = phases.as_array()?.iter().map(|phase| {
        let tasks = phase["tasks"].as_array().into_iter().flatten();
        let items = tasks.filter_map(|task| {
            Some(TodoItem {
                text: task["content"].as_str()?.into(),
                status: match task["status"].as_str()? {
                    "in_progress" => TodoStatus::InProgress,
                    "completed" => TodoStatus::Completed,
                    "abandoned" => TodoStatus::Abandoned,
                    "blocked" => TodoStatus::Blocked,
                    _ => TodoStatus::Pending,
                },
            })
        });
        TodoPhase {
            name: phase["name"].as_str().unwrap_or_default().into(),
            items: items.collect(),
        }
    });
    Some(RuntimeEvent::Todos {
        phases: phases.collect(),
    })
}
fn agent_status(of: &Value) -> Option<SubagentStatus> {
    Some(match of["status"].as_str()? {
        "pending" => SubagentStatus::Pending,
        "started" | "running" => SubagentStatus::Running,
        "completed" => SubagentStatus::Completed,
        "failed" => SubagentStatus::Failed,
        "aborted" => SubagentStatus::Cancelled,
        _ => return None,
    })
}
fn over(status: SubagentStatus) -> bool {
    !matches!(status, SubagentStatus::Pending | SubagentStatus::Running)
}
fn agent_name(of: &Value) -> String {
    of["agent"].as_str().unwrap_or("subagent").into()
}
/// What a subagent is for: OMP's words for it, or how its task begins.
fn described(of: &Value) -> Option<String> {
    let said = |key: &str| {
        let mut lines = of[key].as_str()?.lines().map(str::trim);
        lines.find(|line| !line.is_empty()).map(str::to_owned)
    };
    said("description").or_else(|| said("assignment"))
}
/// What OMP does by itself, in words for the person who waits.
fn notice(kind: &str, frame: &Value) -> Option<RuntimeEvent> {
    let own = |level, message: &str, source: &str| {
        Some(RuntimeEvent::Notice {
            level,
            message: message.into(),
            source: Some(source.into()),
        })
    };
    let compacts = |level, message| own(level, message, "compaction");
    match kind {
        "auto_compaction_start" => {
            compacts(NoticeLevel::Info, "OMP is shortening the conversation.")
        }
        "auto_compaction_end" if frame["errorMessage"].is_string() => compacts(
            NoticeLevel::Warning,
            "OMP could not shorten the conversation.",
        ),
        "auto_compaction_end" if frame["aborted"] == true => compacts(
            NoticeLevel::Info,
            "OMP stopped shortening the conversation.",
        ),
        "auto_compaction_end" if frame["result"].is_object() => compacts(
            NoticeLevel::Info,
            "OMP shortened the conversation to make room for more.",
        ),
        "auto_retry_start" => {
            let (attempt, most) = (frame["attempt"].as_u64()?, frame["maxAttempts"].as_u64()?);
            // OMP does not round it.
            let seconds = (frame["delayMs"].as_f64().unwrap_or(0.0) / 1000.0).ceil();
            let message = format!(
                "The model did not answer. OMP asks again in {seconds} s (attempt {attempt} of {most})."
            );
            own(NoticeLevel::Warning, &message, "retry")
        }
        "retry_fallback_applied" => {
            let message = format!(
                "The model did not answer. OMP goes on with {}.",
                redact_text(frame["to"].as_str()?)
            );
            own(NoticeLevel::Warning, &message, "retry")
        }
        "extension_error" if frame["error"].is_string() => own(
            NoticeLevel::Warning,
            "An extension of OMP failed.",
            "extension",
        ),
        "notice" => said(&frame["level"], frame),
        "extension_ui_request" if frame["method"] == "notify" => said(&frame["notifyType"], frame),
        _ => None,
    }
}
/// A message OMP or an extension wrote for the person.
fn said(level: &Value, frame: &Value) -> Option<RuntimeEvent> {
    let message = frame["message"].as_str()?;
    if message.trim().is_empty() {
        return None;
    }
    Some(RuntimeEvent::Notice {
        level: match level.as_str() {
            Some("error") => NoticeLevel::Error,
            Some("warning") => NoticeLevel::Warning,
            _ => NoticeLevel::Info,
        },
        message: redact_text(message).into_owned(),
        source: frame["source"].as_str().map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn update(id: &str, text: &str) -> Value {
        json!({"type":"tool_execution_update","toolCallId":id,"toolName":"bash",
            "partialResult":{"content":[{"type":"text","text":text}],"details":{}}})
    }
    fn output(events: &[RuntimeEvent]) -> Vec<&str> {
        let outputs = events.iter().filter_map(|event| match event {
            RuntimeEvent::ToolDetail {
                part: ToolDetailPart::Output,
                text,
                ..
            } => Some(text.as_str()),
            _ => None,
        });
        outputs.collect()
    }
    #[test]
    fn what_a_call_prints_quickly_is_shown_now_and_then() {
        let mut details = Details::default();
        assert_eq!(output(&details.read(&update("a", "1"))), ["1"]);
        // Another call prints for itself.
        assert_eq!(output(&details.read(&update("b", "x"))), ["x"]);
        for text in ["1 2", "1 2 3"] {
            assert!(details.read(&update("a", text)).is_empty());
        }
        assert!(details.due().is_empty());
        std::thread::sleep(OUTPUT_EVERY);
        assert_eq!(output(&details.due()), ["1 2 3"]);
        assert!(details.due().is_empty());
        details.read(&update("a", "1 2 3 4"));
        let end = json!({"type":"tool_execution_end","toolCallId":"a","toolName":"bash","result":{"content":[]},"isError":false});
        assert!(output(&details.read(&end)).is_empty());
        std::thread::sleep(OUTPUT_EVERY);
        assert!(details.due().is_empty(), "the result replaced it");
    }
    #[test]
    fn a_result_says_what_was_left_out_of_it() {
        let end = |result: Value| json!({"type":"tool_execution_end","toolCallId":"a","toolName":"bash","result":result,"isError":false});
        let read = |result| {
            let events = Details::default().read(&end(result));
            events.into_iter().find_map(|event| match event {
                RuntimeEvent::ToolDetail {
                    text, truncated, ..
                } => Some((text, truncated)),
                _ => None,
            })
        };
        let cut = json!({"content":[{"type":"text","text":"end"},{"type":"image","data":"AA"}],"details":{"meta":{"truncation":{"direction":"tail"}}}});
        assert_eq!(read(cut), Some(("end\n[image]".into(), true)));
        assert_eq!(read(json!({"content":[]})), Some((String::new(), false)));
        assert_eq!(read(json!("odd")), None);
    }
    #[test]
    fn usage_adds_up_for_one_turn_and_an_unknown_price_is_none() {
        let mut details = Details {
            window: Some(200),
            ..Details::default()
        };
        let end = |cost: f64| json!({"type":"message_end","message":{"role":"assistant","usage":{"input":10,"output":1,"totalTokens":50,"cost":{"total":cost}}}});
        let mut read = |cost| match details.read(&end(cost)).pop() {
            Some(RuntimeEvent::Usage { usage }) => usage,
            other => panic!("{other:?}"),
        };
        let first = read(0.0);
        assert_eq!((first.input_tokens, first.cost_micro_usd), (Some(10), None));
        assert_eq!(first.cache_read_tokens, None);
        let second = read(0.5);
        assert_eq!(second.input_tokens, Some(20));
        assert_eq!(second.cost_micro_usd, Some(500_000));
        assert_eq!(second.context_tokens, Some(50));
        assert_eq!(second.context_window, Some(200));
        details.begin();
        let Some(RuntimeEvent::Usage { usage }) = details.read(&end(0.0)).pop() else {
            panic!("no usage");
        };
        assert_eq!(usage.input_tokens, Some(10));
        assert_eq!(usage.context_window, Some(200));
    }
    #[test]
    fn a_subagent_that_ended_does_not_start_again_by_late_news() {
        let mut details = Details::default();
        let life = |status: &str| json!({"type":"subagent_lifecycle","payload":{"id":"0-A","agent":"explore","status":status}});
        let works = json!({"type":"subagent_progress","payload":{"progress":{"id":"0-A","agent":"explore","status":"running","toolCount":3,"tokens":7}}});
        assert_eq!(details.read(&life("started")).len(), 1);
        assert_eq!(details.read(&works).len(), 1);
        assert_eq!(details.read(&works).len(), 0);
        assert!(matches!(
            details.read(&life("completed"))[..],
            [RuntimeEvent::Subagent {
                status: SubagentStatus::Completed,
                tool_calls: Some(3),
                tokens: Some(7),
                ..
            }]
        ));
        assert_eq!(details.read(&works).len(), 0);
        // It can be asked to go on.
        assert_eq!(details.read(&life("started")).len(), 1);
        assert_eq!(details.read(&works).len(), 0);
    }
    #[test]
    fn a_failure_of_a_provider_is_never_quoted() {
        for frame in [
            json!({"type":"auto_retry_start","attempt":1,"maxAttempts":3,"delayMs":1,"errorMessage":"private"}),
            json!({"type":"retry_fallback_applied","from":"a/b","to":"c/d","reason":"private"}),
            json!({"type":"auto_compaction_end","aborted":false,"errorMessage":"private"}),
            json!({"type":"extension_error","event":"x","error":"private"}),
        ] {
            let events = Details::default().read(&frame);
            assert_eq!(events.len(), 1, "{frame}");
            assert!(!format!("{events:?}").contains("private"), "{events:?}");
        }
        // A step OMP found it does not need.
        let skipped = json!({"type":"auto_compaction_end","aborted":false,"skipped":true});
        assert!(Details::default().read(&skipped).is_empty());
    }
}
