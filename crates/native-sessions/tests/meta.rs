//! Conversation metadata: its own sealed record beside the conversation.
use aidex_native_sessions::{
    SessionConfig, SessionMeta, SessionStore, SessionUsage, SessionWorktree, VerificationCommand,
};
use aidex_vault::{KdfParams, SecretString, VaultService, VaultServiceConfig};
use rusqlite::Connection;
use serde_json::json;
use std::{path::PathBuf, sync::Arc};

struct Fixture {
    dir: tempfile::TempDir,
    vault: Arc<VaultService>,
}

impl Fixture {
    fn new() -> (Self, SessionStore) {
        let dir = tempfile::tempdir().unwrap();
        let vault = Arc::new(
            VaultService::open(
                dir.path().join("vault"),
                VaultServiceConfig {
                    kdf: KdfParams::new(8, 1, 1).unwrap(),
                    idle_timeout: None,
                },
            )
            .unwrap(),
        );
        vault.init(&passphrase(), false).unwrap();
        let fixture = Self { dir, vault };
        let store = fixture.store();
        (fixture, store)
    }
    fn database(&self) -> PathBuf {
        self.dir.path().join("sessions.sqlite3")
    }
    fn store(&self) -> SessionStore {
        SessionStore::open(self.database(), self.vault.clone()).unwrap()
    }
    /// Change the database file as another build would, with no store open.
    fn sql(&self, statement: &str) {
        Connection::open(self.database())
            .unwrap()
            .execute_batch(statement)
            .unwrap();
    }
    fn rows(&self) -> i64 {
        Connection::open(self.database())
            .unwrap()
            .query_row("SELECT COUNT(*) FROM session_meta", [], |row| row.get(0))
            .unwrap()
    }
}

fn passphrase() -> SecretString {
    SecretString::from("fixture-passphrase".to_owned())
}

fn config() -> SessionConfig {
    serde_json::from_value(json!({
        "title": "title", "mode": "chat", "provider_id": "fixture", "model_id": "small"
    }))
    .unwrap()
}

fn full() -> SessionMeta {
    SessionMeta {
        updated_at: Some(5),
        archived_at: Some(4),
        snoozed_until: Some(3),
        settled_at: Some(2),
        unread: Some(true),
        effort: Some("high".into()),
        worktree: Some(SessionWorktree {
            path: "workspaces/worktrees/one".into(),
            branch: "aidex/one".into(),
            base: None,
            unknown: Default::default(),
        }),
        verification: Some(vec![VerificationCommand {
            command: "run-the-private-tests".into(),
            timeout_secs: 60,
            required: true,
            unknown: Default::default(),
        }]),
        usage: Some(SessionUsage {
            input_tokens: Some(10),
            ..Default::default()
        }),
        commands: vec![aidex_native_sessions::MetaCommand {
            id: "command".into(),
            fingerprint: "arguments".into(),
        }],
        unknown: Default::default(),
    }
}

#[test]
fn metadata_is_absent_until_saved_then_sealed_and_durable() {
    let (fixture, store) = Fixture::new();
    let session = store.create(config()).unwrap();
    assert_eq!(
        store.session_meta(&session.id).unwrap(),
        SessionMeta::default()
    );
    store
        .update_session_meta(&session.id, |meta| {
            *meta = full();
            Ok(())
        })
        .unwrap();
    // The conversation itself is untouched, its closed configuration included.
    assert_eq!(
        serde_json::to_value(store.get(&session.id).unwrap()).unwrap(),
        serde_json::to_value(&session).unwrap()
    );
    drop(store);
    let bytes = std::fs::read(fixture.database()).unwrap();
    for text in ["run-the-private-tests", "aidex/one", "archived_at"] {
        assert!(!String::from_utf8_lossy(&bytes).contains(text), "{text}");
    }

    let store = fixture.store();
    assert_eq!(store.session_meta(&session.id).unwrap(), full());
    fixture.vault.lock();
    assert!(store.session_meta(&session.id).is_err());
    assert!(
        store
            .update_session_meta(&session.id, |meta| {
                meta.unread = None;
                Ok(())
            })
            .is_err()
    );
    fixture.vault.unlock(&passphrase()).unwrap();
    assert_eq!(store.session_meta(&session.id).unwrap(), full());
}

#[test]
fn a_failed_change_saves_nothing_and_unknown_conversations_have_no_metadata() {
    let (fixture, store) = Fixture::new();
    let session = store.create(config()).unwrap();
    let error = store
        .update_session_meta(&session.id, |meta| {
            meta.archived_at = Some(1);
            Err::<(), _>("refused".to_string())
        })
        .unwrap_err();
    assert_eq!(error, "refused");
    assert_eq!(
        store.session_meta(&session.id).unwrap(),
        SessionMeta::default()
    );
    assert_eq!(
        store.session_meta("session_gone").unwrap_err(),
        "session not found"
    );
    assert_eq!(
        store
            .update_session_meta("session_gone", |_| Ok(()))
            .unwrap_err(),
        "session not found"
    );
    assert_eq!(fixture.rows(), 0);
}

#[test]
fn a_database_of_a_build_without_metadata_opens_and_gains_it() {
    let (fixture, store) = Fixture::new();
    let session = store.create(config()).unwrap();
    store.begin(&session.id, "hello", "once", None).unwrap();
    drop(store);
    // The older schema is this one without the table.
    fixture.sql("DROP TABLE session_meta");

    let store = fixture.store();
    let detail = store.get(&session.id).unwrap();
    assert_eq!(detail.messages[0].content, "hello");
    assert_eq!(
        store.session_meta(&session.id).unwrap(),
        SessionMeta::default()
    );
    store
        .update_session_meta(&session.id, |meta| {
            meta.unread = Some(true);
            Ok(())
        })
        .unwrap();
    assert_eq!(store.session_meta(&session.id).unwrap().unread, Some(true));
}

#[test]
fn fields_of_a_newer_build_survive_a_read_and_a_change() {
    let (fixture, store) = Fixture::new();
    let session = store.create(config()).unwrap();
    // What a newer build would have written: this one keeps unknown fields as
    // they are, so it can stand in for it.
    let newer = json!({
        "unread": true,
        "priority": {"level": 3},
        "worktree": {"path": "w", "branch": "b", "locked": true},
        "verification": [
            {"command": "c", "timeout_secs": 1, "required": false, "approved_by": "user"}
        ],
        "usage": {"output_tokens": 7, "reasoning_tokens": 5}
    });
    let decoded: SessionMeta = serde_json::from_value(newer.clone()).unwrap();
    store
        .update_session_meta(&session.id, |meta| {
            *meta = decoded;
            Ok(())
        })
        .unwrap();
    drop(store);

    let store = fixture.store();
    let meta = store.session_meta(&session.id).unwrap();
    assert_eq!(meta.unread, Some(true));
    assert_eq!(meta.unknown["priority"], json!({"level": 3}));
    assert_eq!(serde_json::to_value(&meta).unwrap(), newer);
    store
        .update_session_meta(&session.id, |meta| {
            meta.unread = None;
            meta.archived_at = Some(9);
            Ok(())
        })
        .unwrap();
    let mut expected = newer;
    expected.as_object_mut().unwrap().remove("unread");
    expected["archived_at"] = json!(9);
    assert_eq!(
        serde_json::to_value(store.session_meta(&session.id).unwrap()).unwrap(),
        expected
    );
}

#[test]
fn metadata_goes_with_its_conversation_and_never_to_another() {
    let (fixture, store) = Fixture::new();
    let [first, second] = [(); 2].map(|()| store.create(config()).unwrap().id);
    for id in [&first, &second] {
        store
            .update_session_meta(id, |meta| {
                meta.effort = Some(id.clone());
                Ok(())
            })
            .unwrap();
    }
    assert!(store.delete(&first).unwrap());
    assert!(store.session_meta(&first).is_err());
    assert_eq!(fixture.rows(), 1);
    // A record moved to another conversation does not open there.
    let third = store.create(config()).unwrap().id;
    drop(store);
    fixture.sql(&format!(
        "INSERT INTO session_meta SELECT '{third}', payload FROM session_meta"
    ));
    let store = fixture.store();
    assert!(store.session_meta(&third).is_err());
    assert_eq!(
        store.session_meta(&second).unwrap().effort,
        Some(second.clone())
    );
    drop(store);
    // An older build deletes a conversation without its record.
    fixture.sql(&format!("DELETE FROM sessions WHERE id='{second}'"));
    drop(fixture.store());
    assert_eq!(fixture.rows(), 1, "only the record of {third} is left");
}
