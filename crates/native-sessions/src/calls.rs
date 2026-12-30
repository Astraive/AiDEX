//! The tool calls an external runtime makes, in a conversation's messages.
use aidex_providers::{ChatMessage, Role};
use std::collections::HashSet;

/// The result of a call whose end the runtime never reported.
const UNFINISHED: &str = "Tool execution did not complete successfully. Inspect the \
                          workspace before retrying; effects may be unknown.";

/// Where the reply with the call `id` is.
pub fn call_holder(messages: &[ChatMessage], id: &str) -> Option<usize> {
    let calls = |message: &ChatMessage| message.tool_calls.iter().any(|call| call.id == id);
    messages.iter().rposition(calls)
}
/// Put the result of the call `id` after its reply and the results that reply
/// has already. Returns where it is.
pub fn add_call_result(messages: &mut Vec<ChatMessage>, id: &str, result: &str) -> usize {
    let after = call_holder(messages, id).map_or(messages.len(), |at| {
        let results = messages[at + 1..].iter();
        at + 1 + results.take_while(|m| m.role == Role::Tool).count()
    });
    messages.insert(after, ChatMessage::tool_result(id, result));
    after
}
/// Give every call in `messages` that has no result one that says so.
pub fn end_open_calls(messages: &mut Vec<ChatMessage>) {
    let answered: HashSet<_> = messages
        .iter()
        .filter_map(|message| message.tool_call_id.clone())
        .collect();
    let calls = messages.iter().flat_map(|message| &message.tool_calls);
    let open: Vec<_> = calls
        .filter(|call| !answered.contains(&call.id))
        .map(|call| call.id.clone())
        .collect();
    for id in open {
        add_call_result(messages, &id, UNFINISHED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aidex_providers::ToolCall;

    #[test]
    fn calls_that_never_ended_get_a_result_that_says_so() {
        let call = |id: &str| ToolCall {
            id: id.into(),
            name: "bash".into(),
            arguments: "{}".into(),
            provider_metadata: None,
        };
        let mut reply = ChatMessage::assistant("");
        reply.tool_calls = vec![call("a"), call("b")];
        let mut messages = vec![ChatMessage::user("go"), reply];
        assert_eq!(add_call_result(&mut messages, "b", "2"), 2);
        messages.push(ChatMessage::assistant("Then"));
        end_open_calls(&mut messages);
        end_open_calls(&mut messages);
        let told: Vec<_> = messages
            .iter()
            .map(|m| (m.tool_call_id.as_deref(), m.content.as_str()))
            .collect();
        assert_eq!(
            told,
            [
                (None, "go"),
                (None, ""),
                (Some("b"), "2"),
                (Some("a"), UNFINISHED),
                (None, "Then"),
            ]
        );
    }
}
