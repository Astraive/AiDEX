//! Lists, metadata changes and search over sealed conversations.
use aidex_native_sessions::{
    MetaChange, RunStatus, SearchRequest, SessionConfig, SessionStore, now,
};
use aidex_providers::ChatMessage;
use aidex_vault::{KdfParams, SecretString, VaultService, VaultServiceConfig};
use rusqlite::Connection;
use serde_json::json;
use std::sync::Arc;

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
    fn store(&self) -> SessionStore {
        SessionStore::open(self.dir.path().join("sessions.sqlite3"), self.vault.clone()).unwrap()
    }
    fn sql(&self, statement: &str) {
        Connection::open(self.dir.path().join("sessions.sqlite3"))
            .unwrap()
            .execute_batch(statement)
            .unwrap();
    }
}

fn passphrase() -> SecretString {
    SecretString::from("fixture-passphrase".to_owned())
}

fn config(title: &str) -> SessionConfig {
    serde_json::from_value(json!({
        "title": title, "mode": "chat", "provider_id": "fixture", "model_id": "small"
    }))
    .unwrap()
}

fn set_status(store: &SessionStore, session: &str, run: &str, status: RunStatus) {
    store
        .update(session, |s| {
            s.runs.iter_mut().find(|r| r.id == run).unwrap().status = status;
            Ok(())
        })
        .unwrap();
}

#[test]
fn listing_a_thousand_conversations_decrypts_no_history() {
    let (fixture, store) = Fixture::new();
    for n in 0..1000 {
        store.create(config(&format!("conversation {n}"))).unwrap();
    }
    drop(store);
    let store = fixture.store();

    let listed = store.list().unwrap();

    assert_eq!(listed.len(), 1000);
    assert!(
        listed
            .iter()
            .all(|s| s.title.is_some() && s.updated_at.is_some())
    );
    assert_eq!(store.body_reads(), 0);
}

#[test]
fn a_conversation_saved_without_a_list_record_is_read_once() {
    let (fixture, store) = Fixture::new();
    let session = store.create(config("from an older build")).unwrap();
    drop(store);
    // As a build without the record leaves it.
    fixture.sql("DELETE FROM session_listing");
    let store = fixture.store();

    for _ in 0..3 {
        let listed = store.list().unwrap();
        assert_eq!(listed[0].title.as_deref(), Some("from an older build"));
        assert_eq!(listed[0].updated_at, Some(session.created_at));
    }
    assert_eq!(store.body_reads(), 1);
}

#[test]
fn a_list_record_of_an_earlier_save_is_not_believed() {
    let (fixture, store) = Fixture::new();
    let session = store.create(config("first")).unwrap();
    fixture.sql("CREATE TABLE kept AS SELECT * FROM session_listing");
    store
        .update(&session.id, |s| {
            s.configuration.title = "second".into();
            Ok(())
        })
        .unwrap();
    // An older build saves the conversation and leaves the record as it was.
    fixture.sql("DELETE FROM session_listing; INSERT INTO session_listing SELECT * FROM kept");

    assert_eq!(store.list().unwrap()[0].title.as_deref(), Some("second"));
}

#[test]
fn commands_apply_once() {
    let (_fixture, store) = Fixture::new();
    let id = store.create(config("title")).unwrap().id;
    let change = |command: &str, change| store.change_conversation(&id, command, &change);

    let archived = change("a", MetaChange::Archive).unwrap();
    assert!(archived.archived_at.is_some());
    assert!(
        change("b", MetaChange::Unarchive)
            .unwrap()
            .archived_at
            .is_none()
    );
    // The first command again, after it was undone.
    assert_eq!(
        change("p", MetaChange::Pin(true)).unwrap().pinned,
        Some(true)
    );
    assert_eq!(
        change("q", MetaChange::Pin(false)).unwrap().pinned,
        Some(false)
    );
    assert_eq!(
        change("p", MetaChange::Pin(true)).unwrap().pinned,
        Some(false)
    );
    assert!(change("p", MetaChange::Pin(false)).is_err());
    assert!(
        change("a", MetaChange::Archive)
            .unwrap()
            .archived_at
            .is_none()
    );
    assert!(
        change("a", MetaChange::Unarchive)
            .unwrap_err()
            .contains("command id reused")
    );

    let renamed = change("c", MetaChange::Rename("  New name ".into())).unwrap();
    assert_eq!(renamed.title.as_deref(), Some("New name"));
    assert_eq!(store.get(&id).unwrap().configuration.title, "New name");
    for bad in ["", "  ", "two\nlines", &"x".repeat(513)] {
        assert!(change("d", MetaChange::Rename(bad.into())).is_err());
    }
    assert!(change("e", MetaChange::Snooze(Some(now() - 1))).is_err());
    assert!(change("", MetaChange::Archive).is_err());
}

#[test]
fn settling_and_snoozing_replace_each_other() {
    let (_fixture, store) = Fixture::new();
    let id = store.create(config("title")).unwrap().id;
    let change = |command: &str, change| store.change_conversation(&id, command, &change).unwrap();
    let until = now() + 60_000;

    assert_eq!(
        change("a", MetaChange::Snooze(Some(until))).snoozed_until,
        Some(until)
    );
    let settled = change("b", MetaChange::Settle(true));
    assert!(settled.settled_at.is_some() && settled.snoozed_until.is_none());
    let snoozed = change("c", MetaChange::Snooze(Some(until)));
    assert!(snoozed.settled_at.is_none());
    assert_eq!(
        change("d", MetaChange::MarkRead { unread: true }).unread,
        Some(true)
    );
    assert_eq!(
        change("e", MetaChange::MarkRead { unread: false }).unread,
        Some(false)
    );
}

#[test]
fn an_approval_brings_a_conversation_back_from_wherever_it_was_put() {
    let (_fixture, store) = Fixture::new();
    for (command, aside) in [
        ("archive", MetaChange::Archive),
        ("settle", MetaChange::Settle(true)),
        ("snooze", MetaChange::Snooze(Some(now() + 60_000))),
    ] {
        let id = store.create(config(command)).unwrap().id;
        let run = store.begin(&id, "hello", "send", None).unwrap().id;
        set_status(&store, &id, &run, RunStatus::Running);
        let put_aside = |s: &aidex_native_sessions::SessionSummary| {
            s.archived_at.is_some() || s.settled_at.is_some() || s.snoozed_until.is_some()
        };
        let before = store.change_conversation(&id, command, &aside).unwrap();
        assert!(put_aside(&before), "{command}");

        set_status(&store, &id, &run, RunStatus::WaitingApproval);
        let back = store.summary(&id).unwrap();
        assert!(!put_aside(&back) && back.unread == Some(true), "{back:?}");
    }

    // A run that only ends leaves the conversation in the archive.
    let id = store.create(config("ends")).unwrap().id;
    let run = store.begin(&id, "hello", "send", None).unwrap().id;
    store
        .change_conversation(&id, "archive", &MetaChange::Archive)
        .unwrap();
    set_status(&store, &id, &run, RunStatus::Failed);
    let ended = store.summary(&id).unwrap();
    assert!(ended.archived_at.is_some() && ended.unread == Some(true));
}

#[test]
fn an_approval_or_a_failure_ends_a_snooze_and_a_completion_does_not() {
    let (_fixture, store) = Fixture::new();
    let id = store.create(config("title")).unwrap().id;
    let snooze = |command: &str| {
        store
            .change_conversation(&id, command, &MetaChange::Snooze(Some(now() + 60_000)))
            .unwrap()
    };
    store
        .change_conversation(&id, "settle", &MetaChange::Settle(true))
        .unwrap();
    let run = store.begin(&id, "hello", "send", None).unwrap().id;
    // A new message reopens a settled conversation.
    assert!(store.summary(&id).unwrap().settled_at.is_none());
    set_status(&store, &id, &run, RunStatus::Running);

    snooze("s1");
    set_status(&store, &id, &run, RunStatus::WaitingApproval);
    let woken = store.summary(&id).unwrap();
    assert_eq!((woken.snoozed_until, woken.unread), (None, Some(true)));

    // Snoozing what already waits holds until something new happens.
    assert!(snooze("s2").snoozed_until.is_some());
    set_status(&store, &id, &run, RunStatus::WaitingApproval);
    assert!(store.summary(&id).unwrap().snoozed_until.is_some());

    set_status(&store, &id, &run, RunStatus::Completed);
    assert!(store.summary(&id).unwrap().snoozed_until.is_some());

    let run = store.begin(&id, "again", "send-2", None).unwrap().id;
    snooze("s3");
    set_status(&store, &id, &run, RunStatus::Failed);
    assert!(store.summary(&id).unwrap().snoozed_until.is_none());
}

#[test]
fn search_reads_titles_and_messages_in_pages() {
    let (_fixture, store) = Fixture::new();
    let by_title = store.create(config("The Aardvark plan")).unwrap().id;
    let by_message = store.create(config("other")).unwrap().id;
    store
        .update(&by_message, |s| {
            s.messages
                .push(ChatMessage::system("aardvark in a system message"));
            s.messages
                .push(ChatMessage::user("where does the AARDVARK sleep?"));
            Ok(())
        })
        .unwrap();
    store.create(config("unrelated")).unwrap();
    let search = |cursor, archived| {
        store
            .search(&SearchRequest {
                query: "aardvark".into(),
                cursor,
                limit: 1,
                archived,
            })
            .unwrap()
    };

    let first = search(None, None);
    assert_eq!(first.matches[0].session.id, by_message);
    assert!(!first.matches[0].title_match);
    assert_eq!(first.matches[0].message_index, Some(1));
    assert!(
        first.matches[0]
            .snippet
            .as_deref()
            .unwrap()
            .contains("AARDVARK sleep")
    );
    let second = search(first.next_cursor, None);
    assert_eq!(second.matches[0].session.id, by_title);
    assert!(second.matches[0].title_match && second.matches[0].snippet.is_none());
    assert!(second.next_cursor.is_none());

    store
        .change_conversation(&by_title, "a", &MetaChange::Archive)
        .unwrap();
    assert_eq!(search(None, Some(true)).matches[0].session.id, by_title);
}

#[test]
fn a_locked_vault_lists_ids_and_finds_nothing() {
    let (fixture, store) = Fixture::new();
    let id = store.create(config("secret title")).unwrap().id;
    fixture.vault.lock();

    let found = store
        .search(&SearchRequest {
            query: "secret".into(),
            limit: 10,
            ..Default::default()
        })
        .unwrap();

    assert!(found.locked && found.matches.is_empty() && found.next_cursor.is_none());
    let listed = store.list().unwrap();
    assert!(listed[0].title.is_none() && listed[0].updated_at.is_none());
    assert!(
        store
            .change_conversation(&id, "a", &MetaChange::Archive)
            .is_err()
    );
}

#[test]
fn deleting_a_conversation_removes_its_list_record() {
    let (fixture, store) = Fixture::new();
    let id = store.create(config("title")).unwrap().id;
    assert!(store.delete(&id).unwrap());
    let rows: i64 = Connection::open(fixture.dir.path().join("sessions.sqlite3"))
        .unwrap()
        .query_row("SELECT COUNT(*) FROM session_listing", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 0);
}

#[test]
fn a_search_page_is_bounded_when_the_filter_passes_over_everything() {
    let (_fixture, store) = Fixture::new();
    for _ in 0..1001 {
        store.create(config("needle")).unwrap();
    }
    let mut request = SearchRequest {
        query: "needle".into(),
        limit: 10,
        archived: Some(true),
        ..Default::default()
    };

    let first = store.search(&request).unwrap();
    assert!(first.matches.is_empty());
    request.cursor = first.next_cursor;
    assert!(request.cursor.is_some());
    let second = store.search(&request).unwrap();

    assert!(second.matches.is_empty() && second.next_cursor.is_none());
}

#[test]
fn a_list_record_that_cannot_be_written_does_not_stop_the_list() {
    // A failed statement, and a failure that takes the transaction with it.
    for action in ["ABORT", "ROLLBACK"] {
        let (fixture, store) = Fixture::new();
        for title in ["one", "two"] {
            store.create(config(title)).unwrap();
        }
        fixture.sql(&format!(
            "DELETE FROM session_listing;
             CREATE TRIGGER full BEFORE INSERT ON session_listing
             BEGIN SELECT RAISE({action}, 'database or disk is full'); END"
        ));

        let listed = store.list().unwrap();

        let titles: Vec<_> = listed.iter().filter_map(|s| s.title.as_deref()).collect();
        assert_eq!(titles, ["two", "one"]);
    }
}

#[test]
fn listing_nothing_stores_no_record_key() {
    let (fixture, store) = Fixture::new();

    assert!(store.list().unwrap().is_empty());

    assert!(fixture.vault.list_secrets().unwrap().is_empty());
}
