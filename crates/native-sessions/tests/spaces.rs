//! Spaces: sealed records beside the conversations they group.
use aidex_native_sessions::{
    AttachmentSource, ForkRequest, INLINE_ATTACHMENT_BYTES, MAX_SPACES, MetaChange,
    NATIVE_RECORD_KEY_SECRET, NewAttachment, SessionConfig, SessionDetail, SessionStore,
    SpaceChange, SpaceConversations, SpaceError, SpaceMemoryMode,
};
use aidex_vault::{KdfParams, SecretName, SecretString, VaultService, VaultServiceConfig};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

struct Fixture {
    dir: tempfile::TempDir,
    vault: Arc<VaultService>,
}

impl Fixture {
    fn without_vault() -> (Self, SessionStore) {
        let dir = tempfile::tempdir().unwrap();
        let config = VaultServiceConfig {
            kdf: KdfParams::new(8, 1, 1).unwrap(),
            idle_timeout: None,
        };
        let vault = Arc::new(VaultService::open(dir.path().join("vault"), config).unwrap());
        let fixture = Self { dir, vault };
        let store = fixture.store();
        (fixture, store)
    }
    fn new() -> (Self, SessionStore) {
        let (fixture, store) = Self::without_vault();
        fixture.vault.init(&passphrase(), false).unwrap();
        (fixture, store)
    }
    fn database(&self) -> PathBuf {
        self.dir.path().join("sessions.sqlite3")
    }
    fn store(&self) -> SessionStore {
        SessionStore::open(self.database(), self.vault.clone()).unwrap()
    }
    /// Change the database file as another build would.
    fn sql(&self, statement: &str) {
        Connection::open(self.database())
            .unwrap()
            .execute_batch(statement)
            .unwrap();
    }
    fn count(&self, table: &str) -> i64 {
        Connection::open(self.database())
            .unwrap()
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    }
    /// Everything stored about conversations, as an older build reads it.
    fn conversation_rows(&self) -> Vec<(String, String, Vec<u8>)> {
        let db = Connection::open(self.database()).unwrap();
        let mut statement = db
            .prepare("SELECT id,status,payload FROM sessions ORDER BY id")
            .unwrap();
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }
}

fn passphrase() -> SecretString {
    SecretString::from("fixture-passphrase".to_owned())
}

fn config(title: &str) -> SessionConfig {
    serde_json::from_value(json!({
        "title": title, "provider_id": "fixture", "model_id": "small"
    }))
    .unwrap()
}

fn change(settings: Value) -> SpaceChange {
    serde_json::from_value(settings).unwrap()
}

fn create(store: &SessionStore, name: &str) -> String {
    store
        .create_space(change(json!({"name": name})))
        .unwrap()
        .space
        .id
}

/// The space a conversation's list entry names.
fn space_of(store: &SessionStore, session: &str) -> Option<String> {
    store.summary(session).unwrap().space_id
}

#[test]
fn a_space_is_sealed_durable_and_changed_at_the_revision_that_was_read() {
    let (fixture, store) = Fixture::new();
    let space = store
        .create_space(change(json!({
            "name": "  Quarterly plan ",
            "icon": "folder",
            "color": "chart-2",
            "instructions": "Answer in short sentences.",
            "defaults": {
                "provider_id": "fixture", "model_id": "small", "runtime_id": "omp", "mode": "agent"
            },
            "workspace_ids": ["wsp_1", "wsp_2"],
            "memory_mode": "isolated"
        })))
        .unwrap()
        .space;
    assert_eq!((space.name.as_str(), space.revision), ("Quarterly plan", 1));
    drop(store);
    let bytes = std::fs::read(fixture.database()).unwrap();
    for text in ["Quarterly plan", "short sentences", "chart-2", "wsp_1"] {
        assert!(!String::from_utf8_lossy(&bytes).contains(text), "{text}");
    }

    let store = fixture.store();
    assert_eq!(store.space(&space.id).unwrap().space, space);
    let update = |revision, settings| store.update_space(&space.id, revision, change(settings));
    let changed = update(1, json!({"instructions": "Answer in French."}))
        .unwrap()
        .space;
    assert_eq!(changed.revision, 2);
    assert_eq!(changed.instructions, "Answer in French.");
    assert_eq!(changed.memory_mode, SpaceMemoryMode::Isolated);
    assert_eq!(changed.defaults, space.defaults, "absent settings stay");
    assert_eq!(
        update(1, json!({"name": "Late"})).unwrap_err(),
        SpaceError::Changed { revision: 2 }
    );
    // Neither a change that sets nothing new nor archiving is a revision: what
    // the space says is the same.
    assert_eq!(update(2, json!({"icon": "folder"})).unwrap().space, changed);
    let archived = store.archive_space(&space.id, true).unwrap().space;
    assert!(archived.archived_at.is_some());
    assert_eq!(
        store.archive_space(&space.id, true).unwrap().space,
        archived
    );
    assert_eq!(
        store.archive_space(&space.id, false).unwrap().space,
        changed
    );
    assert_eq!(
        update(2, json!({"defaults": {}})).unwrap().space.defaults,
        Default::default()
    );
}

#[test]
fn settings_outside_their_rules_are_refused_and_nothing_is_saved() {
    let (fixture, store) = Fixture::new();
    let many: Vec<String> = (0..33).map(|n| format!("wsp_{n}")).collect();
    for (field, settings) in [
        ("name", json!({})),
        ("name", json!({"name": " "})),
        ("name", json!({"name": "two\nlines"})),
        ("name", json!({"name": "x".repeat(65)})),
        ("icon", json!({"name": "a", "icon": "../icon"})),
        ("color", json!({"name": "a", "color": "#ff0000"})),
        (
            "instructions",
            json!({"name": "a", "instructions": "é".repeat(8001)}),
        ),
        (
            "defaults",
            json!({"name": "a", "defaults": {"model_id": "small"}}),
        ),
        (
            "defaults",
            json!({"name": "a", "defaults": {"provider_id": "Not One", "model_id": "small"}}),
        ),
        ("workspace_ids", json!({"name": "a", "workspace_ids": many})),
        (
            "workspace_ids",
            json!({"name": "a", "workspace_ids": ["wsp_1", "wsp_1"]}),
        ),
        (
            "workspace_ids",
            json!({"name": "a", "workspace_ids": ["/home/user"]}),
        ),
    ] {
        match store.create_space(change(settings.clone())) {
            Err(SpaceError::Invalid { field: found, .. }) => assert_eq!(found, field),
            other => panic!("{settings}: {other:?}"),
        }
    }
    // A space has no say in permissions.
    for settings in [
        json!({"name": "a", "permission_mode": "full_access"}),
        json!({"name": "a", "defaults": {"permission_mode": "full_access"}}),
    ] {
        assert!(serde_json::from_value::<SpaceChange>(settings).is_err());
    }
    assert_eq!(fixture.count("spaces"), 0);
    let longest = json!({"name": "é".repeat(64), "instructions": "é".repeat(8000)});
    store.create_space(change(longest)).unwrap();
}

#[test]
fn names_differ_by_more_than_case_and_a_drive_holds_a_limited_number() {
    let (fixture, store) = Fixture::new();
    let first = create(&store, "Écriture");
    let second = create(&store, "Other");
    let taken = store.create_space(change(json!({"name": "éCRITURE"})));
    assert_eq!(taken.unwrap_err(), SpaceError::NameTaken);
    let rename = |id: &str, name: &str| store.update_space(id, 1, change(json!({"name": name})));
    assert_eq!(
        rename(&second, "écriture").unwrap_err(),
        SpaceError::NameTaken
    );
    assert_eq!(rename(&first, "écriture").unwrap().space.name, "écriture");

    let listed: Vec<_> = store.list_spaces().unwrap().spaces;
    assert_eq!(
        listed.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        {
            let mut ids = [first.as_str(), second.as_str()];
            ids.sort_unstable_by(|a, b| b.cmp(a));
            ids
        },
        "newest first"
    );

    let fill = MAX_SPACES - 3;
    fixture.sql(&format!(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<{fill})
         INSERT INTO spaces SELECT 'spc_'||i, x'00' FROM n"
    ));
    create(&store, "Last");
    let surplus = store.create_space(change(json!({"name": "One more"})));
    assert_eq!(surplus.unwrap_err(), SpaceError::TooMany);
}

#[test]
fn a_conversation_is_in_one_space_and_keeps_its_own_configuration() {
    let (fixture, store) = Fixture::new();
    let session = store.create(config("chat")).unwrap().id;
    let before = fixture.conversation_rows();
    let linked =
        json!({"name": "First", "workspace_ids": ["wsp_1"], "defaults": {"mode": "agent"}});
    let first = store.create_space(change(linked)).unwrap().space.id;
    let second = create(&store, "Second");
    let size = |space: &str| store.space(space).unwrap().conversations;

    let added = store.add_to_space(&first, &session).unwrap();
    assert_eq!(added.space_id.as_ref(), Some(&first));
    store.add_to_space(&first, &session).unwrap();
    assert_eq!((size(&first), size(&second)), (1, 0));
    store.add_to_space(&second, &session).unwrap();
    assert_eq!((size(&first), size(&second)), (0, 1));
    assert_eq!(
        store.remove_from_space(&first, &session).unwrap().space_id,
        Some(second.clone()),
        "it left that space already"
    );
    // What a run works from is untouched, so an older build reads it too and a
    // space gives no access.
    assert_eq!(fixture.conversation_rows(), before);

    let entries = store.list_spaces().unwrap().spaces;
    let entry = entries.iter().find(|space| space.id == second).unwrap();
    assert_eq!(entry.conversations, 1);
    assert_eq!(store.list().unwrap()[0].space_id, Some(second.clone()));

    assert_eq!(
        store.remove_from_space(&second, &session).unwrap().space_id,
        None
    );
    for (space, session, missing) in [
        ("spc_gone", session.as_str(), "space not found"),
        (first.as_str(), "session_gone", "session not found"),
    ] {
        let error = store.add_to_space(space, session).unwrap_err();
        assert_eq!(error, SpaceError::Store(missing.into()));
    }
    assert_eq!(fixture.count("space_members"), 0);
}

#[test]
fn a_conversation_starts_in_a_space_or_not_at_all() {
    let (fixture, store) = Fixture::new();
    let space = create(&store, "Space");
    let started = store.create_in_space(&space, config("chat")).unwrap();
    assert_eq!(space_of(&store, &started.id), Some(space.clone()));
    assert_eq!(store.space(&space).unwrap().conversations, 1);
    // The configuration a run starts from is that of any other conversation.
    let plain = store.create(config("chat")).unwrap();
    let written = |session: &SessionDetail| json!(session.configuration);
    assert_eq!(written(&started), written(&plain));

    let gone = store.create_in_space("spc_gone", config("chat"));
    assert_eq!(gone.unwrap_err(), "space not found");
    assert_eq!(fixture.count("sessions"), 2);
}

#[test]
fn a_conversation_does_not_change_spaces_during_a_run() {
    let (_fixture, store) = Fixture::new();
    let [first, second] = ["First", "Second"].map(|name| create(&store, name));
    let session = store.create(config("chat")).unwrap().id;
    store.add_to_space(&first, &session).unwrap();
    let run = store.begin(&session, "hello", "send", None).unwrap();

    let refused = Err(SpaceError::RunActive);
    let summary = store.add_to_space(&second, &session);
    assert_eq!(summary.map(|_| ()), refused);
    let summary = store.remove_from_space(&first, &session);
    assert_eq!(summary.map(|_| ()), refused);
    for conversations in [SpaceConversations::Keep, SpaceConversations::Delete] {
        let fingerprint = store.space(&first).unwrap().delete_fingerprint;
        let deleted = store.delete_space(&first, conversations, Some(&fingerprint));
        assert_eq!(deleted.map(|_| ()), refused);
    }
    // What changes nothing is not refused, and neither is changing the space.
    store.add_to_space(&first, &session).unwrap();
    store.remove_from_space(&second, &session).unwrap();
    store
        .update_space(&first, 1, change(json!({"instructions": "New."})))
        .unwrap();
    assert_eq!(space_of(&store, &session), Some(first));

    store
        .update(&session, |s| {
            let stored = s.runs.iter_mut().find(|r| r.id == run.id).unwrap();
            stored.status = aidex_native_sessions::RunStatus::Completed;
            Ok(())
        })
        .unwrap();
    store.add_to_space(&second, &session).unwrap();
    assert_eq!(space_of(&store, &session), Some(second));
}

#[test]
fn a_fork_stays_in_the_space_and_a_deleted_conversation_leaves_it() {
    let (fixture, store) = Fixture::new();
    let space = create(&store, "Space");
    let source = store.create(config("chat")).unwrap().id;
    let fork = |store: &SessionStore| {
        let request = ForkRequest {
            configuration: config("fork"),
            title: None,
            command_id: None,
        };
        store.fork(&source, request).unwrap().id
    };
    let outside = fork(&store);
    store.add_to_space(&space, &source).unwrap();
    let inside = fork(&store);
    assert_eq!(space_of(&store, &outside), None);
    assert_eq!(space_of(&store, &inside), Some(space.clone()));

    assert!(store.delete(&inside).unwrap());
    assert_eq!(store.space(&space).unwrap().conversations, 1);
    drop(store);
    // An older build deletes a conversation and leaves the row.
    fixture.sql(&format!("DELETE FROM sessions WHERE id='{source}'"));
    let store = fixture.store();
    assert_eq!(store.space(&space).unwrap().conversations, 0);
}

#[test]
fn deleting_a_space_keeps_its_conversations_unless_exactly_these_are_confirmed() {
    let (fixture, store) = Fixture::new();
    let space = create(&store, "Space");
    let [first, second, other] = ["one", "two", "other"].map(|title| {
        let id = store.create(config(title)).unwrap().id;
        store
            .change_conversation(&id, "c", &MetaChange::Archive)
            .unwrap();
        id
    });
    // Larger than what a row holds, so it has a file.
    let mut image =
        b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\0\0\0\0".to_vec();
    image.extend(b"\0\0\0\0IDAT\0\0\0\0");
    image.resize(INLINE_ATTACHMENT_BYTES + 1, 0);
    store
        .create_attachment(
            &first,
            NewAttachment {
                name: "pixel.png".into(),
                mime: Some("image/png".into()),
                source: Some(AttachmentSource::File),
                bytes: image.into(),
            },
        )
        .unwrap();
    let files = || {
        std::fs::read_dir(fixture.dir.path().join("sessions-attachments"))
            .map(Iterator::count)
            .unwrap_or(0)
    };
    assert_eq!(files(), 1);
    store.add_to_space(&space, &first).unwrap();
    let shown = store.space(&space).unwrap();
    store.add_to_space(&space, &second).unwrap();
    fixture.sql(&format!(
        "INSERT INTO space_sources VALUES('src_1','{space}',x'00',NULL),('src_2','spc_2',x'00',NULL);
         INSERT INTO space_memory VALUES('mem_1','{space}',x'00'),('mem_2','spc_2',x'00');"
    ));

    // Without a confirmation, or with one from before the second came in.
    for fingerprint in [None, Some(shown.delete_fingerprint.as_str())] {
        let refused = store.delete_space(&space, SpaceConversations::Delete, fingerprint);
        assert_eq!(
            refused.unwrap_err(),
            SpaceError::Unconfirmed { conversations: 2 }
        );
    }
    assert_eq!(fixture.count("sessions"), 3);
    assert_eq!(store.space(&space).unwrap().conversations, 2);

    let current = store.space(&space).unwrap().delete_fingerprint;
    let deleted = store
        .delete_space(&space, SpaceConversations::Delete, Some(&current))
        .unwrap();
    assert_eq!(deleted.kept, 0);
    // Ids made in the same millisecond have no order.
    let ids: BTreeSet<_> = deleted.deleted.iter().map(|s| &s.id).collect();
    assert_eq!(ids, BTreeSet::from([&first, &second]));
    assert!(store.get(&first).is_err() && store.get(&second).is_err());
    assert!(store.get(&other).is_ok());
    for table in [
        "sessions",
        "session_meta",
        "session_listing",
        "space_sources",
        "space_memory",
    ] {
        assert_eq!(fixture.count(table), 1, "{table}");
    }
    assert_eq!((fixture.count("attachments"), files()), (0, 0));

    // Kept: the space goes, the conversation stays.
    let space = create(&store, "Space");
    store.add_to_space(&space, &other).unwrap();
    let deleted = store
        .delete_space(&space, SpaceConversations::Keep, None)
        .unwrap();
    assert_eq!((deleted.kept, deleted.deleted.len()), (1, 0));
    assert_eq!(space_of(&store, &other), None);
    assert_eq!(
        store.space(&space).unwrap_err(),
        SpaceError::Store("space not found".into())
    );
    // An empty space has nothing to confirm.
    let space = create(&store, "Space");
    store
        .delete_space(&space, SpaceConversations::Delete, None)
        .unwrap();
    assert_eq!(
        (fixture.count("spaces"), fixture.count("space_members")),
        (0, 0)
    );
}

#[test]
fn a_locked_or_missing_vault_answers_nothing_about_spaces() {
    let refusals = |store: &SessionStore, space: &str, session: &str| -> Vec<String> {
        let keep = SpaceConversations::Keep;
        let refused = [
            store.list_spaces().map(|_| ()),
            store.space(space).map(|_| ()),
            store
                .create_space(change(json!({"name": "New"})))
                .map(|_| ()),
            // Locked comes first, before anything about the arguments.
            store.create_space(SpaceChange::default()).map(|_| ()),
            store
                .update_space(space, 9, change(json!({"name": "New"})))
                .map(|_| ()),
            store.archive_space(space, true).map(|_| ()),
            store.delete_space(space, keep, None).map(|_| ()),
            store.delete_space("spc_gone", keep, None).map(|_| ()),
            store.add_to_space(space, session).map(|_| ()),
            store.remove_from_space(space, session).map(|_| ()),
        ];
        refused
            .into_iter()
            .map(|result| result.unwrap_err().to_string())
            .collect()
    };
    let (fixture, store) = Fixture::without_vault();
    for error in refusals(&store, "spc_1", "session_1") {
        assert_eq!(error, "no vault exists on this drive");
    }

    fixture.vault.init(&passphrase(), false).unwrap();
    // Reading makes no record key.
    assert!(store.list_spaces().unwrap().spaces.is_empty());
    assert!(store.space("spc_1").is_err());
    let key = SecretName::new(NATIVE_RECORD_KEY_SECRET).unwrap();
    assert!(fixture.vault.secret_meta(&key).is_err());

    fixture.vault.lock();
    for error in refusals(&store, "spc_1", "session_1") {
        assert_eq!(error, "the vault is locked");
    }
    fixture.vault.unlock(&passphrase()).unwrap();
    let space = create(&store, "Space");
    let session = store.create(config("chat")).unwrap().id;
    store.add_to_space(&space, &session).unwrap();
    fixture.vault.lock();
    for error in refusals(&store, &space, &session) {
        assert_eq!(error, "the vault is locked");
    }
    let entry = store.list().unwrap().remove(0);
    assert!(entry.locked && entry.space_id.is_none());

    fixture.vault.unlock(&passphrase()).unwrap();
    assert_eq!(store.space(&space).unwrap().conversations, 1);
}

#[test]
fn a_space_that_cannot_be_read_is_named_and_can_be_deleted() {
    let (fixture, store) = Fixture::new();
    let [good, damaged] = ["Good", "Damaged"].map(|name| create(&store, name));
    let session = store.create(config("chat")).unwrap().id;
    store.add_to_space(&damaged, &session).unwrap();
    // The record of another space does not open here.
    fixture.sql(&format!(
        "UPDATE spaces SET payload=(SELECT payload FROM spaces WHERE id='{good}') WHERE id='{damaged}'"
    ));
    let list = store.list_spaces().unwrap();
    assert_eq!(list.spaces.len(), 1);
    assert_eq!(list.unreadable, std::slice::from_ref(&damaged));
    assert_eq!(store.space(&damaged).unwrap_err(), SpaceError::Unreadable);
    let archived = store.archive_space(&damaged, true);
    assert_eq!(archived.unwrap_err(), SpaceError::Unreadable);
    let renamed = store.update_space(&damaged, 1, SpaceChange::default());
    assert_eq!(renamed.unwrap_err(), SpaceError::Unreadable);
    // Its name is unknown, so it stops no other.
    create(&store, "Damaged");
    store
        .delete_space(&damaged, SpaceConversations::Keep, None)
        .unwrap();
    assert!(store.list_spaces().unwrap().unreadable.is_empty());
    assert_eq!(space_of(&store, &session), None);
}

#[test]
fn a_database_of_a_build_without_spaces_opens_and_gains_them() {
    let (fixture, store) = Fixture::new();
    let session = store.create(config("chat")).unwrap().id;
    store.begin(&session, "hello", "send", None).unwrap();
    drop(store);
    // The older schema is this one without the tables.
    fixture.sql(
        "DROP TABLE spaces; DROP TABLE space_members; DROP TABLE space_sources;
         DROP TABLE space_memory;",
    );

    let store = fixture.store();
    assert_eq!(store.get(&session).unwrap().messages[0].content, "hello");
    assert!(store.list_spaces().unwrap().spaces.is_empty());
    let space = create(&store, "Space");
    store.add_to_space(&space, &session).unwrap();
    assert_eq!(space_of(&store, &session), Some(space));
    for table in ["space_sources", "space_memory"] {
        assert_eq!(fixture.count(table), 0);
    }
}
