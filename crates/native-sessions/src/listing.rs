//! What a conversation list shows, sealed in a record of its own so that
//! listing decrypts no history.
//!
//! The record is a copy of facts the conversation holds, written in the same
//! transaction as the conversation and tied to the exact bytes it was made
//! from. A conversation saved by a build that writes no such record (or before
//! it existed) no longer matches: it is read once and the record made again.
//!
//! Saving also keeps the metadata that follows from a run: a run that waits for
//! an approval or fails ends a snooze.
use crate::{
    Mode, RunStatus, SessionDetail, SessionMeta, SessionStore, SessionSummary, StoreError, now,
    sealed::{Domain, cipher},
};
use aidex_vault::VaultState;
use chacha20poly1305::XChaCha20Poly1305;
use rusqlite::{Connection, DatabaseName, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;

/// Bytes of a sealed conversation that change whenever it is sealed again (its
/// nonce).
const TAG_BYTES: usize = 24;

#[derive(Serialize, Deserialize)]
struct Listing {
    body: Vec<u8>,
    title: String,
    pinned: bool,
    workspace_id: Option<String>,
    mode: Mode,
    provider_id: String,
    model_id: String,
    created_at: u64,
    updated_at: u64,
}

impl Listing {
    fn of(s: &SessionDetail, sealed: &[u8], updated_at: u64) -> Self {
        Self {
            body: sealed[..TAG_BYTES].to_vec(),
            title: s.configuration.title.clone(),
            pinned: s.pinned,
            workspace_id: s.configuration.workspace_id.clone(),
            mode: s.configuration.mode,
            provider_id: s.configuration.provider_id.clone(),
            model_id: s.configuration.model_id.clone(),
            created_at: s.created_at,
            updated_at,
        }
    }
}

pub(crate) fn prepare(db: &Connection) -> Result<(), StoreError> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS session_listing(session_id TEXT PRIMARY KEY,payload BLOB NOT NULL);
         DELETE FROM session_listing WHERE session_id NOT IN (SELECT id FROM sessions);",
    )
    .map_err(|e| e.to_string())
}

pub(crate) fn delete(db: &Connection, session_id: &str) -> Result<(), StoreError> {
    db.execute(
        "DELETE FROM session_listing WHERE session_id=?",
        [session_id],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// The stored rows of one conversation, none of them decrypted.
struct Row {
    id: String,
    status: String,
    /// Where the history is, for reading its tag.
    rowid: i64,
    listing: Option<Vec<u8>>,
    meta: Option<Vec<u8>>,
    space_id: Option<String>,
}

const ROWS: &str = "SELECT s.id,s.status,s.rowid,l.payload,m.payload,p.space_id FROM sessions s
    LEFT JOIN session_listing l ON l.session_id=s.id
    LEFT JOIN session_meta m ON m.session_id=s.id
    LEFT JOIN space_members p ON p.session_id=s.id";

fn row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    Ok(Row {
        id: row.get(0)?,
        status: row.get(1)?,
        rowid: row.get(2)?,
        listing: row.get(3)?,
        meta: row.get(4)?,
        space_id: row.get(5)?,
    })
}

/// The tag of a sealed conversation. Read incrementally: selecting any part of
/// the column would load the whole history from the drive.
fn tag(db: &Connection, rowid: i64) -> Result<Vec<u8>, StoreError> {
    let blob = db
        .blob_open(DatabaseName::Main, "sessions", "payload", rowid, true)
        .map_err(|e| e.to_string())?;
    let mut tag = vec![0; blob.len().min(TAG_BYTES)];
    blob.read_at_exact(&mut tag, 0).map_err(|e| e.to_string())?;
    Ok(tag)
}

impl SessionStore {
    /// How many conversation histories this store has decrypted so far.
    pub fn body_reads(&self) -> u64 {
        self.body_reads.load(Ordering::Relaxed)
    }

    /// Every conversation, newest first. While the vault is locked only ids and
    /// statuses are told.
    pub fn list(&self) -> Result<Vec<SessionSummary>, StoreError> {
        let mut db = self.db.lock().map_err(|_| "session store poisoned")?;
        let tx = db.transaction().map_err(|e| e.to_string())?;
        let rows = {
            let mut statement = tx
                .prepare(&format!("{ROWS} ORDER BY s.id DESC"))
                .map_err(|e| e.to_string())?;
            statement
                .query_map([], row)
                .and_then(Iterator::collect::<Result<Vec<_>, _>>)
                .map_err(|e| e.to_string())?
        };
        // Nothing to open: a new vault is not asked for a record key.
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let cipher = if self.vault.status().state == VaultState::Unlocked {
            Some(cipher(self.key()?.expose())?)
        } else {
            None
        };
        let result = rows
            .into_iter()
            .map(|row| match &cipher {
                Some(cipher) => self.summarize(&tx, cipher, row),
                None => Ok(SessionSummary {
                    id: row.id,
                    status: row.status,
                    locked: true,
                    title: None,
                    pinned: None,
                    workspace_id: None,
                    mode: None,
                    provider_id: None,
                    model_id: None,
                    created_at: None,
                    updated_at: None,
                    archived_at: None,
                    snoozed_until: None,
                    settled_at: None,
                    unread: None,
                    space_id: None,
                }),
            })
            .collect::<Result<Vec<_>, StoreError>>()?;
        // Only list records made again were written. The entries do not depend
        // on them being kept (a full drive).
        let _ = tx.commit();
        Ok(result)
    }

    /// The list entry of one conversation. Fails while the vault is locked.
    pub fn summary(&self, session_id: &str) -> Result<SessionSummary, StoreError> {
        let db = self.db.lock().map_err(|_| "session store poisoned")?;
        self.summary_in(&db, session_id)
    }

    pub(crate) fn summary_in(
        &self,
        db: &Connection,
        session_id: &str,
    ) -> Result<SessionSummary, StoreError> {
        let cipher = cipher(self.key()?.expose())?;
        let row = db
            .query_row(&format!("{ROWS} WHERE s.id=?"), [session_id], row)
            .optional()
            .map_err(|e| e.to_string())?
            .ok_or("session not found")?;
        self.summarize(db, &cipher, row)
    }

    fn summarize(
        &self,
        db: &Connection,
        cipher: &XChaCha20Poly1305,
        row: Row,
    ) -> Result<SessionSummary, StoreError> {
        let tag = tag(db, row.rowid)?;
        let stored = row
            .listing
            .as_deref()
            .and_then(|sealed| {
                Domain::SessionListing
                    .open_record(cipher, &row.id, &row.id, sealed)
                    .ok()
            })
            .and_then(|plain| serde_json::from_slice::<Listing>(&plain).ok())
            .filter(|listing| listing.body == tag);
        let listing = match stored {
            Some(listing) => listing,
            None => {
                let s = self.load(db, &row.id)?;
                let updated_at = s
                    .runs
                    .iter()
                    .map(|run| run.updated_at)
                    .fold(s.created_at, u64::max);
                let listing = Listing::of(&s, &tag, updated_at);
                // A cache: a drive that cannot be written still lists.
                let _ = self.write_listing(db, cipher, &row.id, &listing);
                listing
            }
        };
        // Damaged metadata must not take the whole list with it.
        let meta = row
            .meta
            .as_deref()
            .and_then(|sealed| {
                Domain::SessionMeta
                    .open_record(cipher, &row.id, &row.id, sealed)
                    .ok()
            })
            .and_then(|plain| serde_json::from_slice::<SessionMeta>(&plain).ok())
            .unwrap_or_default();
        Ok(SessionSummary {
            id: row.id,
            status: row.status,
            locked: false,
            title: Some(listing.title),
            pinned: Some(listing.pinned),
            workspace_id: listing.workspace_id,
            mode: Some(listing.mode),
            provider_id: Some(listing.provider_id),
            model_id: Some(listing.model_id),
            created_at: Some(listing.created_at),
            updated_at: Some(listing.updated_at),
            archived_at: meta.archived_at,
            snoozed_until: meta.snoozed_until,
            settled_at: meta.settled_at,
            unread: Some(meta.unread.unwrap_or(false)),
            space_id: row.space_id,
        })
    }

    /// Write the list record of a conversation that was just sealed as `sealed`.
    pub(crate) fn save_listing(
        &self,
        db: &Connection,
        s: &SessionDetail,
        sealed: &[u8],
    ) -> Result<(), StoreError> {
        let cipher = cipher(self.key()?.expose())?;
        self.write_listing(db, &cipher, &s.id, &Listing::of(s, sealed, now()))
    }

    fn write_listing(
        &self,
        db: &Connection,
        cipher: &XChaCha20Poly1305,
        session_id: &str,
        listing: &Listing,
    ) -> Result<(), StoreError> {
        let plain =
            zeroize::Zeroizing::new(serde_json::to_vec(listing).map_err(|e| e.to_string())?);
        let sealed = Domain::SessionListing.seal_record(cipher, session_id, session_id, &plain)?;
        db.execute(
            "INSERT INTO session_listing(session_id,payload) VALUES(?1,?2)
             ON CONFLICT(session_id) DO UPDATE SET payload=excluded.payload",
            params![session_id, sealed],
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    }

    /// Keep the metadata that follows from the runs of `s`, which is about to
    /// be saved. A new message wakes the conversation and reopens a settled one.
    /// A run that now waits for an approval puts it back in sight
    /// ([`wait_for_user`]). One that failed wakes it and marks it unread, and one
    /// that completed marks it unread.
    pub(crate) fn note_run_changes(
        &self,
        db: &Connection,
        s: &SessionDetail,
    ) -> Result<(), StoreError> {
        let (mut sent, mut waits, mut failed, mut finished) = (false, false, false, false);
        for run in &s.runs {
            let before: Option<String> = db
                .query_row("SELECT status FROM runs WHERE id=?", [&run.id], |r| {
                    r.get(0)
                })
                .optional()
                .map_err(|e| e.to_string())?;
            let after = serde_json::to_value(run.status).map_err(|e| e.to_string())?;
            if before.as_deref() == after.as_str() {
                continue;
            }
            let root = run.parent_run_id.is_none();
            sent |= root && before.is_none();
            waits |= run.status == RunStatus::WaitingApproval;
            failed |= root && run.status == RunStatus::Failed;
            finished |= root && run.status == RunStatus::Completed;
        }
        if !(sent || waits || failed || finished) {
            return Ok(());
        }
        // Damaged metadata must not stop the conversation from being saved.
        let Ok(mut meta) = self.load_meta(db, &s.id) else {
            return Ok(());
        };
        let before = meta.clone();
        if sent {
            meta.snoozed_until = None;
            meta.settled_at = None;
        }
        if waits {
            wait_for_user(&mut meta);
        }
        if failed {
            meta.snoozed_until = None;
        }
        if failed || finished {
            meta.unread = Some(true);
        }
        if meta != before {
            self.save_meta(db, &s.id, &meta)?;
        }
        Ok(())
    }

    /// Put a conversation back in sight that now needs the user for something its
    /// record does not show (a question of a running turn).
    pub fn wake(&self, session_id: &str) -> Result<(), StoreError> {
        self.update_session_meta(session_id, |meta| {
            wait_for_user(meta);
            Ok(())
        })
    }
}

/// A run goes on only once the user has answered, so the conversation is no
/// longer put aside in any way, whoever put it there.
fn wait_for_user(meta: &mut SessionMeta) {
    meta.snoozed_until = None;
    meta.settled_at = None;
    meta.archived_at = None;
    meta.unread = Some(true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SessionConfig;
    use aidex_vault::{KdfParams, SecretString, VaultService, VaultServiceConfig};
    use rusqlite::limits::Limit;
    use std::sync::Arc;

    #[test]
    fn listing_loads_no_history_from_the_drive() {
        let dir = tempfile::tempdir().unwrap();
        let config = VaultServiceConfig {
            kdf: KdfParams::new(8, 1, 1).unwrap(),
            idle_timeout: None,
        };
        let vault = Arc::new(VaultService::open(dir.path().join("vault"), config).unwrap());
        vault
            .init(&SecretString::from("fixture-passphrase".to_owned()), false)
            .unwrap();
        let store = SessionStore::open(dir.path().join("sessions.sqlite3"), vault).unwrap();
        let session: SessionConfig = serde_json::from_value(serde_json::json!({
            "title": "long", "provider_id": "fixture", "model_id": "small"
        }))
        .unwrap();
        let id = store.create(session).unwrap().id;
        store
            .update(&id, |s| {
                let text = "history ".repeat(32 * 1024);
                s.messages.push(aidex_providers::ChatMessage::user(text));
                Ok(())
            })
            .unwrap();
        // SQLite now refuses to load any value of the history's size.
        store
            .db
            .lock()
            .unwrap()
            .set_limit(Limit::SQLITE_LIMIT_LENGTH, 4096);

        assert_eq!(store.list().unwrap()[0].title.as_deref(), Some("long"));
        assert!(store.get(&id).is_err(), "the limit refuses the history");
    }
}
