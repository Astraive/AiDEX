//! Conversation metadata methods (`conversation.*`): what a list shows and
//! filters by without changing the conversation's configuration, and search.
//! Every change carries a `command_id`, so sending it again changes nothing.
use crate::{
    errors::RpcError,
    methods::{conversation_changed, native::native_error, native_view as view},
    router::{Router, RouterError},
    rpc::{parse_params, to_result},
    services::Services,
};
use aidex_native_sessions::{MetaChange, SearchRequest};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    id: String,
    command_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rename {
    id: String,
    command_id: String,
    title: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pin {
    id: String,
    command_id: String,
    pinned: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snooze {
    id: String,
    command_id: String,
    /// Required: `null` wakes the conversation.
    #[serde(deserialize_with = "Option::deserialize")]
    until: Option<u64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settle {
    id: String,
    command_id: String,
    #[serde(default)]
    settled: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkRead {
    id: String,
    command_id: String,
    #[serde(default)]
    unread: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    query: String,
    #[serde(default)]
    cursor: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    archived: Option<bool>,
}
const SEARCH_LIMIT: usize = 20;
const MAX_SEARCH_LIMIT: usize = 50;

fn refusal(message: String) -> RpcError {
    match message.strip_prefix("invalid: ") {
        Some(detail) => RpcError::invalid_params(detail),
        None => native_error(message),
    }
}

/// Register `method`, which reads its params as `P` and applies one change.
fn change<P: DeserializeOwned + 'static>(
    router: &mut Router,
    services: &Arc<Services>,
    method: &'static str,
    command: fn(P) -> (String, String, MetaChange),
) -> Result<(), RouterError> {
    let s = services.clone();
    router.register(method, move |_, p: Value| {
        let (id, command_id, change) = command(parse_params(p)?);
        let changed = s
            .native()
            .store()
            .change_conversation(&id, &command_id, &change)
            .map_err(refusal)?;
        conversation_changed(&s, &id, changed.workspace_id.as_deref());
        to_result(&changed)
    })
}

pub(crate) fn register(router: &mut Router, services: &Arc<Services>) -> Result<(), RouterError> {
    change(router, services, "conversation.rename", |p: Rename| {
        (p.id, p.command_id, MetaChange::Rename(p.title))
    })?;
    change(router, services, "conversation.pin", |p: Pin| {
        (p.id, p.command_id, MetaChange::Pin(p.pinned))
    })?;
    change(router, services, "conversation.archive", |p: Command| {
        (p.id, p.command_id, MetaChange::Archive)
    })?;
    change(router, services, "conversation.unarchive", |p: Command| {
        (p.id, p.command_id, MetaChange::Unarchive)
    })?;
    change(router, services, "conversation.snooze", |p: Snooze| {
        (p.id, p.command_id, MetaChange::Snooze(p.until))
    })?;
    change(router, services, "conversation.settle", |p: Settle| {
        let settled = p.settled.unwrap_or(true);
        (p.id, p.command_id, MetaChange::Settle(settled))
    })?;
    change(router, services, "conversation.mark_read", |p: MarkRead| {
        let unread = p.unread;
        (p.id, p.command_id, MetaChange::MarkRead { unread })
    })?;
    let s = services.clone();
    router.register("conversation.search", move |_, p| {
        let p: Search = parse_params(p)?;
        let limit = p.limit.unwrap_or(SEARCH_LIMIT);
        if !(1..=MAX_SEARCH_LIMIT).contains(&limit) {
            return Err(RpcError::invalid_params("search limit must be 1-50"));
        }
        let page = s
            .native()
            .store()
            .search(&SearchRequest {
                query: p.query,
                cursor: p.cursor,
                limit,
                archived: p.archived,
            })
            .map_err(refusal)?;
        view::bounded(
            serde_json::to_value(page).map_err(|e| native_error(e.to_string()))?,
            false,
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        lifecycle::ShutdownSignal,
        router::{CallContext, ClientInfo},
    };
    use aidex_vault::SecretString;
    use serde_json::json;

    fn code(result: Result<Value, RpcError>) -> i32 {
        result.unwrap_err().code
    }

    #[test]
    fn metadata_methods_change_what_lists_and_searches_answer() {
        let drive = crate::services::testing::temp_drive();
        let shutdown = ShutdownSignal::new();
        let services = Arc::new(Services::open(drive.path(), shutdown.clone()).unwrap());
        services
            .vault()
            .init(&SecretString::from("fixture-passphrase".to_owned()), false)
            .unwrap();
        let mut router = Router::new();
        register(&mut router, &services).unwrap();
        crate::methods::native::register(&mut router, &services).unwrap();
        let ctx = CallContext::detached(ClientInfo::new("test", "1"), shutdown);
        let call = |method: &str, params: Value| router.call(&ctx, method, params);
        let create = |title: &str| {
            call(
                "conversation.create",
                json!({"title":title,"provider_id":"fixture","model_id":"small"}),
            )
            .unwrap()["id"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        let (first, second) = (create("first"), create("second"));
        let ids = |filter: Value| {
            call("conversation.list", filter).unwrap()["sessions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s["id"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };

        let archived = call(
            "conversation.archive",
            json!({"id":first,"command_id":"c1"}),
        )
        .unwrap();
        assert!(archived["archived_at"].is_u64() && archived["updated_at"].is_u64());
        assert_eq!(ids(json!({"archived":true})), std::slice::from_ref(&first));
        assert_eq!(
            ids(json!({"archived":false})),
            std::slice::from_ref(&second)
        );
        assert_eq!(ids(json!({"limit":1,"offset":1})).len(), 1);

        let until = aidex_native_sessions::now() + 60_000;
        call(
            "conversation.snooze",
            json!({"id":second,"until":until,"command_id":"c2"}),
        )
        .unwrap();
        assert_eq!(ids(json!({"snoozed":true})), std::slice::from_ref(&second));
        assert_eq!(
            code(call(
                "conversation.snooze",
                json!({"id":second,"command_id":"c3"})
            )),
            -32602
        );
        assert_eq!(
            code(call(
                "conversation.snooze",
                json!({"id":second,"until":1,"command_id":"c4"})
            )),
            -32602
        );
        call(
            "conversation.settle",
            json!({"id":second,"command_id":"c5"}),
        )
        .unwrap();
        assert_eq!(ids(json!({"settled":true})), std::slice::from_ref(&second));
        call(
            "conversation.mark_read",
            json!({"id":second,"unread":true,"command_id":"c6"}),
        )
        .unwrap();
        assert_eq!(ids(json!({"unread":true})), std::slice::from_ref(&second));
        let renamed = call(
            "conversation.rename",
            json!({"id":second,"title":"Zebra crossing","command_id":"c7"}),
        )
        .unwrap();
        assert_eq!(renamed["title"], "Zebra crossing");
        let found = call("conversation.search", json!({"query":"zebra"})).unwrap();
        assert_eq!(found["matches"][0]["id"], second.as_str());
        assert_eq!(found["locked"], false);
        call(
            "conversation.unarchive",
            json!({"id":first,"command_id":"c8"}),
        )
        .unwrap();
        assert_eq!(ids(json!({"archived":true})), Vec::<String>::new());

        // A stored result is read back in pages.
        let store = services.native().store();
        let run = store.begin(&first, "go", "send", None).unwrap();
        let output = "é".repeat(40_000);
        store
            .update(&first, |s| {
                s.messages
                    .push(aidex_providers::ChatMessage::tool_result("call_1", &output));
                Ok(())
            })
            .unwrap();
        let read = |offset: u64| {
            call(
                "run.tool_output",
                json!({"run_id":run.id,"call_id":"call_1","offset":offset}),
            )
            .unwrap()
        };
        let head = read(0);
        assert_eq!(head["total_bytes"], 80_000);
        assert_eq!(head["truncated"], true);
        let rest = read(head["next_offset"].as_u64().unwrap());
        assert_eq!(
            format!(
                "{}{}",
                head["content"].as_str().unwrap(),
                rest["content"].as_str().unwrap()
            ),
            output
        );
        assert_eq!(
            code(call(
                "run.tool_output",
                json!({"run_id":run.id,"call_id":"call_2"})
            )),
            -32002
        );

        assert_eq!(head["complete"], true);
        // A repeated call id needs the result's message index.
        store
            .update(&first, |s| {
                for output in ["one", "two"] {
                    s.messages
                        .push(aidex_providers::ChatMessage::tool_result("call_0", output));
                }
                Ok(())
            })
            .unwrap();
        let repeated = json!({"run_id":run.id,"call_id":"call_0"});
        assert_eq!(code(call("run.tool_output", repeated.clone())), -32004);
        let messages = store.get(&first).unwrap().messages.len();
        let mut chosen = repeated;
        chosen["message_index"] = json!(messages - 2);
        assert_eq!(call("run.tool_output", chosen).unwrap()["content"], "one");

        services.vault().lock();
        let locked = call("conversation.search", json!({"query":"zebra"})).unwrap();
        assert_eq!(locked, json!({"matches":[],"locked":true}));
        assert_eq!(ids(Value::Null).len(), 2);
        assert_eq!(
            code(call("conversation.list", json!({"archived":false}))),
            -32020
        );
        assert_eq!(
            code(call(
                "conversation.archive",
                json!({"id":first,"command_id":"c9"})
            )),
            -32020
        );
    }

    #[test]
    fn a_change_tells_other_windows_which_conversation_to_read_again_and_nothing_else() {
        let drive = crate::services::testing::temp_drive();
        let project = tempfile::tempdir().unwrap();
        let shutdown = ShutdownSignal::new();
        let services = Arc::new(Services::open(drive.path(), shutdown.clone()).unwrap());
        services
            .vault()
            .init(&SecretString::from("fixture-passphrase".to_owned()), false)
            .unwrap();
        let workspace = services
            .workspaces()
            .add_host(project.path(), None)
            .unwrap();
        let mut router = Router::new();
        register(&mut router, &services).unwrap();
        crate::methods::native::register(&mut router, &services).unwrap();
        crate::methods::spaces::register(&mut router, &services).unwrap();
        let ctx = CallContext::detached(ClientInfo::new("test", "1"), shutdown);
        let call = |method: &str, params: Value| router.call(&ctx, method, params);
        // What was published since the last look, as it is stored.
        let seen = std::cell::Cell::new(aidex_events::Cursor::ZERO);
        let published = || {
            let changed = aidex_events::EventFilter::all().with_kind("conversation");
            let page = services.events().replay(&changed, seen.get(), 100).unwrap();
            seen.set(page.next_cursor);
            page.events
                .into_iter()
                .map(|e| {
                    (
                        serde_json::to_value(e.scope).unwrap(),
                        serde_json::to_value(e.event).unwrap(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let change = |workspace: &str, id: &str| {
            (
                json!({"workspace_id": workspace, "session_id": id}),
                json!({"type": "conversation.changed", "data": {}}),
            )
        };

        let config = json!({"title":"Plan","provider_id":"fixture","model_id":"small"});
        let id = call("conversation.create", config.clone()).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(published(), [change("workspace_chat", &id)]);
        let space = call("space.create", json!({"name":"Launch"})).unwrap()["id"].clone();
        let member = json!({"space_id":space,"session_id":id});
        let until = aidex_native_sessions::now() + 60_000;
        for (method, params) in [
            (
                "conversation.rename",
                json!({"id":id,"title":"Private title","command_id":"c1"}),
            ),
            ("conversation.archive", json!({"id":id,"command_id":"c2"})),
            ("conversation.unarchive", json!({"id":id,"command_id":"c3"})),
            (
                "conversation.snooze",
                json!({"id":id,"until":until,"command_id":"c4"}),
            ),
            ("conversation.settle", json!({"id":id,"command_id":"c5"})),
            ("conversation.mark_read", json!({"id":id,"command_id":"c6"})),
            (
                "conversation.pin",
                json!({"id":id,"pinned":true,"command_id":"c9"}),
            ),
            ("space.add_conversation", member.clone()),
            ("space.remove_conversation", member),
        ] {
            call(method, params).unwrap();
            assert_eq!(published(), [change("workspace_chat", &id)], "{method}");
        }

        // Once it is in a project, the project's scope names it.
        let mut moved = config;
        moved["workspace_id"] = json!(workspace.id);
        let configuration = json!({"session_id":id,"configuration":moved});
        call("agent.configuration.set", configuration).unwrap();
        assert_eq!(published(), [change(workspace.id.as_str(), &id)]);

        // A refused change says nothing.
        let refused = json!({"id":id,"title":"","command_id":"c7"});
        assert_eq!(code(call("conversation.rename", refused)), -32602);
        services.vault().lock();
        let locked = json!({"id":id,"command_id":"c8"});
        assert_eq!(code(call("conversation.archive", locked)), -32020);
        assert_eq!(published(), []);
        services
            .vault()
            .unlock(&SecretString::from("fixture-passphrase".to_owned()))
            .unwrap();
        call("conversation.delete", json!({"id":id})).unwrap();
        assert_eq!(published(), [change(workspace.id.as_str(), &id)]);
    }
}
