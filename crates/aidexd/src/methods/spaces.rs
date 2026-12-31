//! `space.*` methods: spaces, and which conversation is in which.
//!
//! A space gives no access to files and changes no permission: these methods
//! store what it says and touch no conversation's configuration.
use crate::{
    errors::{ErrorCode, RpcError},
    methods::{
        conversation_changed,
        native::{forget_conversation_snapshots, native_error},
        space_changed,
    },
    router::{Router, RouterError},
    rpc::{expect_no_params, parse_params, to_result},
    services::Services,
};
use aidex_native_sessions::{SpaceChange, SpaceConversations, SpaceError};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Space {
    id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    id: String,
    /// The revision the patch was made from.
    expected_revision: u64,
    patch: SpaceChange,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    id: String,
    #[serde(default)]
    archived: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Delete {
    id: String,
    #[serde(default)]
    conversations: Option<SpaceConversations>,
    /// The space's `delete_fingerprint`, which confirms that the conversations
    /// it stands for are deleted too.
    #[serde(default)]
    fingerprint: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Member {
    space_id: String,
    session_id: String,
}

fn refusal(error: SpaceError) -> RpcError {
    let message = error.to_string();
    let (code, data) = match error {
        SpaceError::Invalid { field, .. } => (
            ErrorCode::InvalidParams,
            json!({"reason": "invalid_space", "field": field}),
        ),
        SpaceError::TooMany => (ErrorCode::Conflict, json!({"reason": "too_many_spaces"})),
        SpaceError::NameTaken => (ErrorCode::Conflict, json!({"reason": "name_taken"})),
        SpaceError::Changed { revision } => (
            ErrorCode::Conflict,
            json!({"reason": "space_changed", "revision": revision}),
        ),
        SpaceError::Unconfirmed { conversations } => (
            ErrorCode::Conflict,
            json!({"reason": "confirmation_required", "conversations": conversations}),
        ),
        SpaceError::RunActive => (ErrorCode::Conflict, json!({"reason": "run_active"})),
        SpaceError::Unreadable => (ErrorCode::Conflict, json!({"reason": "unreadable"})),
        SpaceError::Store(message) => return native_error(message),
    };
    RpcError::new(code, message).with_data(data)
}

pub(crate) fn register(router: &mut Router, services: &Arc<Services>) -> Result<(), RouterError> {
    let s = services.clone();
    router.register_passive("space.list", move |_, p| {
        expect_no_params(&p)?;
        to_result(&s.native().store().list_spaces().map_err(refusal)?)
    })?;
    let s = services.clone();
    router.register_passive("space.get", move |_, p| {
        let p: Space = parse_params(p)?;
        to_result(&s.native().store().space(&p.id).map_err(refusal)?)
    })?;
    let s = services.clone();
    router.register("space.create", move |_, p| {
        let settings: SpaceChange = parse_params(p)?;
        let created = s.native().store().create_space(settings).map_err(refusal)?;
        space_changed(&s, &created.space.id);
        to_result(&created)
    })?;
    let s = services.clone();
    router.register("space.update", move |_, p| {
        let p: Update = parse_params(p)?;
        let updated = s
            .native()
            .store()
            .update_space(&p.id, p.expected_revision, p.patch)
            .map_err(refusal)?;
        space_changed(&s, &p.id);
        to_result(&updated)
    })?;
    let s = services.clone();
    router.register("space.archive", move |_, p| {
        let p: Archive = parse_params(p)?;
        let archived = p.archived.unwrap_or(true);
        let space = s.native().store().archive_space(&p.id, archived);
        let space = space.map_err(refusal)?;
        space_changed(&s, &p.id);
        to_result(&space)
    })?;
    let s = services.clone();
    router.register("space.delete", move |_, p| {
        let p: Delete = parse_params(p)?;
        let gone = s
            .native()
            .store()
            .delete_space(
                &p.id,
                p.conversations.unwrap_or(SpaceConversations::Keep),
                p.fingerprint.as_deref(),
            )
            .map_err(refusal)?;
        for conversation in &gone.deleted {
            forget_conversation_snapshots(&s, conversation);
            let workspace = conversation.configuration.workspace_id.as_deref();
            conversation_changed(&s, &conversation.id, workspace);
        }
        space_changed(&s, &p.id);
        to_result(&json!({
            "deleted": true,
            "conversations_kept": gone.kept,
            "conversations_deleted": gone.deleted.len(),
        }))
    })?;
    let s = services.clone();
    router.register("space.add_conversation", move |_, p| {
        let p: Member = parse_params(p)?;
        let added = s.native().store().add_to_space(&p.space_id, &p.session_id);
        let added = added.map_err(refusal)?;
        conversation_changed(&s, &added.id, added.workspace_id.as_deref());
        to_result(&added)
    })?;
    let s = services.clone();
    router.register("space.remove_conversation", move |_, p| {
        let p: Member = parse_params(p)?;
        let store = s.native().store();
        let removed = store.remove_from_space(&p.space_id, &p.session_id);
        let removed = removed.map_err(refusal)?;
        conversation_changed(&s, &removed.id, removed.workspace_id.as_deref());
        to_result(&removed)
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
    use serde_json::Value;

    struct Fixture {
        _drive: tempfile::TempDir,
        services: Arc<Services>,
        router: Router,
        context: CallContext,
    }

    impl Fixture {
        fn without_vault() -> Self {
            let drive = crate::services::testing::temp_drive();
            let shutdown = ShutdownSignal::new();
            let services = Arc::new(Services::open(drive.path(), shutdown.clone()).unwrap());
            let mut router = Router::new();
            register(&mut router, &services).unwrap();
            crate::methods::native::register(&mut router, &services).unwrap();
            Self {
                _drive: drive,
                services,
                router,
                context: CallContext::detached(ClientInfo::new("test", "1"), shutdown),
            }
        }
        fn new() -> Self {
            let fixture = Self::without_vault();
            fixture.init();
            fixture
        }
        fn init(&self) {
            self.services
                .vault()
                .init(&SecretString::from("fixture-passphrase".to_owned()), false)
                .unwrap();
        }
        fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
            self.router.call(&self.context, method, params)
        }
        fn ok(&self, method: &str, params: Value) -> Value {
            self.call(method, params)
                .unwrap_or_else(|error| panic!("{method}: {error:?}"))
        }
        /// The error name and `data` of a refused call.
        fn refused(&self, method: &str, params: Value) -> (&'static str, Value) {
            let error = self.call(method, params).unwrap_err();
            (error.kind().unwrap().name(), error.data.unwrap_or_default())
        }
        fn create(&self, method: &str, params: Value) -> String {
            self.ok(method, params)["id"].as_str().unwrap().to_owned()
        }
        fn conversation(&self, title: &str) -> String {
            let config = json!({"title": title, "provider_id": "fixture", "model_id": "small"});
            self.create("conversation.create", config)
        }
        fn conversations(&self, filter: Value) -> Vec<Value> {
            let listed = self.ok("conversation.list", filter);
            let sessions = listed["sessions"].as_array().unwrap();
            sessions.iter().map(|s| s["id"].clone()).collect()
        }
    }

    #[test]
    fn a_space_is_created_changed_archived_and_listed() {
        let f = Fixture::new();
        let created = f.ok(
            "space.create",
            json!({
                "name": "Launch", "icon": "rocket", "color": "chart-3",
                "instructions": "Write for customers.", "memory_mode": "isolated",
                "defaults": {"provider_id": "fixture", "model_id": "small", "mode": "agent"},
                // Only a reference: the project may be on another drive.
                "workspace_ids": ["wsp_gone"],
            }),
        );
        let id = &created["id"];
        assert_eq!(f.ok("space.get", json!({"id": id})), created);
        assert_eq!(created["workspace_ids"], json!(["wsp_gone"]));
        assert_eq!(
            (&created["revision"], &created["conversations"]),
            (&json!(1), &json!(0))
        );

        let update = |revision: u64, patch: Value| json!({"id": id, "expected_revision": revision, "patch": patch});
        let renamed = f.ok("space.update", update(1, json!({"name": "Launch week"})));
        assert_eq!(renamed["name"], "Launch week");
        assert_eq!(renamed["revision"], 2);
        assert_eq!(renamed["instructions"], created["instructions"]);
        assert_eq!(
            f.refused("space.update", update(1, json!({"name": "Late"}))),
            (
                "conflict",
                json!({"reason": "space_changed", "revision": 2})
            )
        );
        assert_eq!(
            f.refused("space.update", update(2, json!({"color": "#fff"}))),
            (
                "invalid_params",
                json!({"reason": "invalid_space", "field": "color"})
            )
        );
        assert_eq!(
            f.refused("space.create", json!({"name": "LAUNCH WEEK"})),
            ("conflict", json!({"reason": "name_taken"}))
        );
        for params in [
            json!({}),
            json!({"name": "a", "permission_mode": "full_access"}),
        ] {
            assert_eq!(f.refused("space.create", params).0, "invalid_params");
        }
        assert_eq!(
            f.refused("space.get", json!({"id": "spc_gone"})).0,
            "not_found"
        );

        assert!(f.ok("space.archive", json!({"id": id}))["archived_at"].is_u64());
        let listed = f.ok("space.list", Value::Null);
        assert_eq!(listed["spaces"].as_array().unwrap().len(), 1);
        assert!(listed["spaces"][0]["archived_at"].is_u64());
        assert_eq!(listed["unreadable"], json!([]));
        assert_eq!(
            f.ok("space.archive", json!({"id": id, "archived": false})),
            renamed
        );
    }

    #[test]
    fn a_conversation_joins_and_leaves_a_space_without_gaining_a_project_or_a_permission() {
        let f = Fixture::new();
        let root = tempfile::tempdir().unwrap();
        let workspace = f
            .services
            .workspaces()
            .add_host(root.path(), Some("project"))
            .unwrap();
        let [first, second] = ["First", "Second"].map(|name| {
            let linked = json!({
                "name": name, "workspace_ids": [workspace.id], "defaults": {"mode": "agent"}
            });
            f.create("space.create", linked)
        });
        let inside = f.conversation("inside");
        f.conversation("outside");
        let before = f.ok("conversation.get", json!({"id": inside}));

        let member = |space: &str| json!({"space_id": space, "session_id": inside});
        let entry = f.ok("space.add_conversation", member(&first));
        assert_eq!(entry["space_id"], first.as_str());
        assert_eq!(entry["title"], "inside");
        let moved = f.ok("space.add_conversation", member(&second));
        assert_eq!(moved["space_id"], second.as_str());
        assert_eq!(
            f.conversations(json!({"space_id": first})),
            [] as [Value; 0]
        );
        assert_eq!(
            f.conversations(json!({"space_id": second})),
            [inside.as_str()]
        );
        assert_eq!(f.conversations(Value::Null).len(), 2);
        // The project, mode and permissions a run starts with are the same.
        assert_eq!(f.ok("conversation.get", json!({"id": inside})), before);
        assert!(before["workspace_id"].is_null());

        let run = f
            .services
            .native()
            .store()
            .begin(&inside, "go", "send", None)
            .unwrap();
        let active = ("conflict", json!({"reason": "run_active"}));
        assert_eq!(f.refused("space.add_conversation", member(&first)), active);
        assert_eq!(
            f.refused("space.remove_conversation", member(&second)),
            active
        );
        assert_eq!(f.refused("space.delete", json!({"id": second})), active);
        f.ok("run.cancel", json!({"id": run.id}));
        let left = f.ok("space.remove_conversation", member(&second));
        assert!(left.get("space_id").is_none());
        let gone = json!({"space_id": second, "session_id": "session_gone"});
        assert_eq!(f.refused("space.add_conversation", gone).0, "not_found");
    }

    #[test]
    fn a_conversation_is_created_in_a_space_that_exists() {
        let f = Fixture::new();
        let space = f.create("space.create", json!({"name": "Space"}));
        let config = |space: Value| {
            json!({
                "title": "Plan", "provider_id": "fixture", "model_id": "small", "space_id": space
            })
        };
        let inside = f.create("conversation.create", config(json!(space)));
        assert_eq!(
            f.conversations(json!({"space_id": space})),
            [inside.as_str()]
        );
        let outside = f.create("conversation.create", config(Value::Null));
        assert_eq!(
            f.refused("conversation.create", config(json!("spc_gone")))
                .0,
            "not_found"
        );
        assert_eq!(
            f.refused("conversation.create", config(json!(7))).0,
            "invalid_params"
        );
        let mut all = f.conversations(Value::Null);
        all.sort_by_key(|id| id.to_string());
        let mut expected = [json!(inside), json!(outside)];
        expected.sort_by_key(|id| id.to_string());
        assert_eq!(all, expected);
    }

    #[test]
    fn every_change_of_a_space_is_published_without_what_it_says() {
        let f = Fixture::new();
        let seen = std::cell::Cell::new(aidex_events::Cursor::ZERO);
        let published = || {
            let mut changes = aidex_events::EventFilter::all().with_kind("space");
            changes = changes.with_kind("conversation");
            let page = f
                .services
                .events()
                .replay(&changes, seen.get(), 100)
                .unwrap();
            seen.set(page.next_cursor);
            let events = page.events.into_iter();
            events
                .map(|e| {
                    let scope = serde_json::to_value(e.scope).unwrap();
                    (scope, serde_json::to_value(e.event).unwrap())
                })
                .collect::<Vec<_>>()
        };
        let space = f.create("space.create", json!({"name": "Private name"}));
        let changed = || {
            let event = json!({"type": "space.changed", "data": {"space_id": space}});
            (json!({}), event)
        };
        assert_eq!(published(), [changed()]);
        let patch = json!({"instructions": "Private text"});
        for (method, params) in [
            (
                "space.update",
                json!({"id": space, "expected_revision": 1, "patch": patch}),
            ),
            ("space.archive", json!({"id": space})),
        ] {
            f.ok(method, params);
            assert_eq!(published(), [changed()], "{method}");
        }
        let taken = json!({"name": "PRIVATE NAME"});
        assert_eq!(f.refused("space.create", taken).0, "conflict");
        assert_eq!(published(), []);

        let inside = f.conversation("inside");
        let member = json!({"space_id": space, "session_id": inside});
        f.ok("space.add_conversation", member);
        published();
        let fingerprint = f.ok("space.get", json!({"id": space}))["delete_fingerprint"].clone();
        let confirmed = json!({
            "id": space, "conversations": "delete", "fingerprint": fingerprint
        });
        f.ok("space.delete", confirmed);
        let conversation = (
            json!({"workspace_id": "workspace_chat", "session_id": inside}),
            json!({"type": "conversation.changed", "data": {}}),
        );
        assert_eq!(published(), [conversation, changed()]);
    }

    #[test]
    fn a_space_that_cannot_be_read_says_so_and_can_be_deleted() {
        let f = Fixture::new();
        let [good, damaged] =
            ["Good", "Damaged"].map(|name| f.create("space.create", json!({"name": name})));
        let database = f.services.paths().sessions().join("native.sqlite3");
        // The record of another space does not open here.
        rusqlite::Connection::open(database)
            .unwrap()
            .execute(
                "UPDATE spaces SET payload=(SELECT payload FROM spaces WHERE id=?1) WHERE id=?2",
                [&good, &damaged],
            )
            .unwrap();
        assert_eq!(
            f.ok("space.list", Value::Null)["unreadable"],
            json!([damaged])
        );
        for (method, params) in [
            ("space.get", json!({"id": damaged})),
            (
                "space.update",
                json!({"id": damaged, "expected_revision": 1, "patch": {"name": "New"}}),
            ),
            ("space.archive", json!({"id": damaged})),
        ] {
            assert_eq!(
                f.refused(method, params),
                ("conflict", json!({"reason": "unreadable"})),
                "{method}"
            );
        }
        f.ok("space.delete", json!({"id": damaged}));
        assert_eq!(f.ok("space.list", Value::Null)["unreadable"], json!([]));
    }

    #[test]
    fn deleting_conversations_with_their_space_needs_the_current_fingerprint() {
        let f = Fixture::new();
        let space = f.create("space.create", json!({"name": "Space"}));
        let (first, second) = (f.conversation("first"), f.conversation("second"));
        let add = |session: &str| {
            let member = json!({"space_id": space, "session_id": session});
            f.ok("space.add_conversation", member);
            f.ok("space.get", json!({"id": space}))["delete_fingerprint"].clone()
        };
        let shown = add(&first);
        let current = add(&second);

        for fingerprint in [Value::Null, shown] {
            let params =
                json!({"id": space, "conversations": "delete", "fingerprint": fingerprint});
            assert_eq!(
                f.refused("space.delete", params),
                (
                    "conflict",
                    json!({"reason": "confirmation_required", "conversations": 2})
                )
            );
        }
        assert_eq!(f.conversations(json!({"space_id": space})).len(), 2);
        assert_eq!(
            f.ok(
                "space.delete",
                json!({"id": space, "conversations": "delete", "fingerprint": current})
            ),
            json!({"deleted": true, "conversations_kept": 0, "conversations_deleted": 2})
        );
        assert_eq!(f.conversations(Value::Null).len(), 0);

        // Without a word about them, conversations stay.
        let space = f.create("space.create", json!({"name": "Space"}));
        let kept = f.conversation("kept");
        f.ok(
            "space.add_conversation",
            json!({"space_id": space, "session_id": kept}),
        );
        assert_eq!(
            f.ok("space.delete", json!({"id": space})),
            json!({"deleted": true, "conversations_kept": 1, "conversations_deleted": 0})
        );
        assert_eq!(f.conversations(Value::Null), [kept.as_str()]);
        assert_eq!(
            f.refused("space.delete", json!({"id": space})).0,
            "not_found"
        );
    }

    #[test]
    fn every_space_method_answers_that_the_vault_is_locked() {
        let f = Fixture::without_vault();
        let refuse_all = |space: &str, session: &str| {
            let methods: Vec<_> = f
                .router
                .methods()
                .filter(|method| method.starts_with("space."))
                .collect();
            assert_eq!(methods.len(), 8);
            for method in methods {
                let params = match method {
                    "space.list" => json!({}),
                    "space.create" => json!({"name": "New"}),
                    "space.update" => {
                        json!({"id": space, "expected_revision": 1, "patch": {"name": "New"}})
                    }
                    "space.get" | "space.archive" | "space.delete" => json!({"id": space}),
                    _ => json!({"space_id": space, "session_id": session}),
                };
                let error = f.call(method, params).unwrap_err();
                assert_eq!(error.kind(), Some(ErrorCode::VaultLocked), "{method}");
            }
        };
        refuse_all("spc_gone", "session_gone");
        f.init();
        let space = f.create("space.create", json!({"name": "Space"}));
        let session = f.conversation("chat");
        f.services.vault().lock();
        refuse_all(&space, &session);
        refuse_all("spc_gone", "session_gone");
        let locked = f.call("conversation.list", json!({"space_id": space}));
        assert_eq!(locked.unwrap_err().kind(), Some(ErrorCode::VaultLocked));
    }
}
