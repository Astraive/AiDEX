//! OMP asks before it runs a tool by opening a dialog with the choices
//! "Approve" and "Deny". Its text is all the dialog has: the tool, sometimes
//! why it asks, and what the call would do. It does not name the call, so
//! AiDEX pairs it with the one call of that tool that has started and did not
//! ask yet. When there are several, or none, the person sees the dialog's own
//! text alone and AiDEX answers nothing by itself.
//!
//! In OMP's own mode for accepted edits a file outside the project is written
//! without a question. So AiDEX has OMP ask for every edit, and answers itself
//! only those that `edits.rs` finds to be ordinary.
use super::edits;
use serde_json::{Value, json};
use std::path::Path;

const APPROVE: &str = "Approve";
const DENY: &str = "Deny";

/// A tool call that has started.
#[derive(Clone, Debug)]
pub(crate) struct Call {
    pub id: String,
    tool: String,
    pub arguments: Value,
    asked: bool,
}
/// The calls of the running turn that have not ended.
#[derive(Debug, Default)]
pub(crate) struct Calls(Vec<Call>);
/// A request to run a tool.
#[derive(Debug)]
pub(crate) struct Ask {
    /// The dialog's id, which the answer names.
    id: Value,
    pub tool: String,
    /// What OMP shows the person, unchanged.
    pub text: String,
    /// The call it is about, when that is certain.
    pub call: Option<Call>,
}
impl Calls {
    pub fn observe(&mut self, frame: &Value) {
        let Some(id) = frame["toolCallId"].as_str() else {
            return;
        };
        match frame["type"].as_str() {
            Some("tool_execution_start") => {
                self.0.retain(|call| call.id != id);
                self.0.push(Call {
                    id: id.to_owned(),
                    tool: frame["toolName"].as_str().unwrap_or_default().to_owned(),
                    arguments: frame["args"].clone(),
                    asked: false,
                });
            }
            Some("tool_execution_end") => self.0.retain(|call| call.id != id),
            _ => {}
        }
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
    /// The request `frame` makes, if it is one.
    pub fn ask(&mut self, frame: &Value) -> Option<Ask> {
        let (tool, text) = asked(frame)?;
        let mut calls = self
            .0
            .iter_mut()
            .filter(|call| !call.asked && call.tool == tool);
        let call = match (calls.next(), calls.next()) {
            (Some(call), None) => {
                call.asked = true;
                Some(call.clone())
            }
            _ => None,
        };
        Some(Ask {
            id: frame["id"].clone(),
            tool: tool.to_owned(),
            text: text.to_owned(),
            call,
        })
    }
}
impl Ask {
    pub fn answer(&self, approved: bool) -> Value {
        let choice = if approved { APPROVE } else { DENY };
        json!({"type":"extension_ui_response","id":self.id,"value":choice})
    }
    /// What the person decides about: OMP's own words, and the call as the
    /// agent made it.
    pub fn arguments(&self) -> Value {
        let mut arguments = json!({"request": self.text});
        if let Some(call) = &self.call {
            arguments["tool_call_id"] = json!(call.id);
            arguments["arguments"] = call.arguments.clone();
        }
        arguments
    }
    /// Whether this only edits ordinary files of the project in `workspace`.
    /// Without its call nothing is certain.
    pub fn edits_only(&self, workspace: &Path) -> bool {
        self.call
            .as_ref()
            .is_some_and(|call| edits::ordinary(&self.tool, &self.text, &call.arguments, workspace))
    }
}
/// The tool and the text of a dialog that asks to run one.
fn asked(frame: &Value) -> Option<(&str, &str)> {
    if frame["type"] != "extension_ui_request"
        || frame["method"] != "select"
        || !frame["id"].is_string()
        || frame["options"] != json!([APPROVE, DENY])
    {
        return None;
    }
    let text = frame["title"].as_str()?;
    let tool = text.lines().next()?.strip_prefix("Allow tool: ")?.trim();
    (!tool.is_empty()).then_some((tool, text))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn start(id: &str, tool: &str, arguments: &Value) -> Value {
        json!({"type":"tool_execution_start","toolCallId":id,"toolName":tool,"args":arguments})
    }
    fn dialog(text: &str) -> Value {
        json!({"type":"extension_ui_request","id":"ui-1","method":"select","title":text,"options":["Approve","Deny"]})
    }
    #[test]
    fn a_request_is_paired_only_with_the_one_call_it_can_be_about() {
        let mut calls = Calls::default();
        let text = "Allow tool: bash\nCommand: make";
        // Nothing started: a helper inside a code cell can ask too.
        assert!(calls.ask(&dialog(text)).unwrap().call.is_none());
        calls.observe(&start("a", "bash", &json!({"command":"make"})));
        calls.observe(&start("other", "eval", &json!({})));
        let ask = calls.ask(&dialog(text)).unwrap();
        assert_eq!(ask.call.as_ref().unwrap().id, "a");
        assert_eq!(
            ask.arguments(),
            json!({"request":text,"tool_call_id":"a","arguments":{"command":"make"}})
        );
        // The same call does not ask twice, so this one is about something else.
        let ask = calls.ask(&dialog(text)).unwrap();
        assert!(ask.call.is_none());
        assert_eq!(ask.arguments(), json!({"request":text}));
        calls.observe(&start("b", "bash", &json!({"command":"one"})));
        calls.observe(&start("c", "bash", &json!({"command":"two"})));
        assert!(calls.ask(&dialog(text)).unwrap().call.is_none());
        calls.observe(&json!({"type":"tool_execution_end","toolCallId":"b","toolName":"bash"}));
        assert_eq!(calls.ask(&dialog(text)).unwrap().call.unwrap().id, "c");
    }
    #[test]
    fn only_a_dialog_that_asks_to_run_a_tool_is_a_request() {
        let mut calls = Calls::default();
        for frame in [
            json!({"type":"extension_ui_request","id":"1","method":"select","title":"Pick one","options":["Approve","Deny"]}),
            json!({"type":"extension_ui_request","id":"1","method":"select","title":"Allow tool: bash","options":["Yes","No"]}),
            json!({"type":"extension_ui_request","id":"1","method":"confirm","title":"Allow tool: bash","options":["Approve","Deny"]}),
            json!({"type":"extension_ui_request","id":1,"method":"select","title":"Allow tool: bash","options":["Approve","Deny"]}),
            dialog("Allow tool: "),
        ] {
            assert!(calls.ask(&frame).is_none(), "{frame}");
        }
        let ask = calls.ask(&dialog("Allow tool: bash")).unwrap();
        for (approved, value) in [(true, "Approve"), (false, "Deny")] {
            assert_eq!(
                ask.answer(approved),
                json!({"type":"extension_ui_response","id":"ui-1","value":value})
            );
        }
    }
    #[test]
    fn an_edit_counts_only_with_the_call_it_is_about() {
        let project = tempfile::tempdir().unwrap();
        let text = "Allow tool: write\nPath: a.txt\nContent:\nx";
        let mut calls = Calls::default();
        assert!(!calls.ask(&dialog(text)).unwrap().edits_only(project.path()));
        calls.observe(&start("w", "write", &json!({"path":"a.txt","content":"x"})));
        assert!(calls.ask(&dialog(text)).unwrap().edits_only(project.path()));
    }
}
