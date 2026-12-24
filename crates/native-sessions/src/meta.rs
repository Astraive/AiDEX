//! What a list shows about a conversation and what its next run starts from,
//! kept apart from the conversation itself: reading it decrypts one small record
//! instead of the whole history, and a change to it rewrites no message.
//!
//! The record grows with the product, so every field is optional and a field
//! this build does not know is kept as it was. `SessionConfig` is closed to
//! unknown fields instead, and must not take these.
use crate::{
    SessionStore, StoreError,
    sealed::{Domain, cipher},
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The metadata of one conversation. Times are Unix milliseconds. An absent
/// field means the default: never archived, read, the runtime's own effort.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionMeta {
    /// When the conversation last changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<u64>,
    /// Hidden from the active list until then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snoozed_until: Option<u64>,
    /// When the user marked the conversation as done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settled_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unread: Option<bool>,
    /// Reasoning effort of the next run, in the runtime's own words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// The git worktree the conversation works in instead of its project.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<SessionWorktree>,
    /// Commands that check a finished run, in order. Absent when nobody set any,
    /// empty when the user wants none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verification: Option<Vec<VerificationCommand>>,
    /// What every run of the conversation used together.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<SessionUsage>,
    /// The last commands that changed the conversation, so a repeated one
    /// changes nothing.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<MetaCommand>,
    /// Fields of a newer build.
    #[serde(flatten)]
    pub unknown: Map<String, Value>,
}

/// One applied change: the caller's id for it and a digest of its arguments.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetaCommand {
    pub id: String,
    pub fingerprint: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionWorktree {
    /// Relative to the drive root, with `/` separators: the drive's mount point
    /// changes between hosts.
    pub path: String,
    pub branch: String,
    /// The commit the branch started from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(flatten)]
    pub unknown: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationCommand {
    pub command: String,
    pub timeout_secs: u32,
    /// Whether the run counts as failed when this command fails.
    pub required: bool,
    #[serde(flatten)]
    pub unknown: Map<String, Value>,
}

/// Token totals. A value nobody reported is absent, never zero.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionUsage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<u64>,
    /// Cost in millionths of a US dollar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_micro_usd: Option<u64>,
    #[serde(flatten)]
    pub unknown: Map<String, Value>,
}

/// Create the table, which older builds neither create nor read, and drop the
/// records of conversations such a build deleted.
pub(crate) fn prepare(db: &Connection) -> Result<(), StoreError> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS session_meta(session_id TEXT PRIMARY KEY,payload BLOB NOT NULL);
         DELETE FROM session_meta WHERE session_id NOT IN (SELECT id FROM sessions);",
    )
    .map_err(|e| e.to_string())
}

pub(crate) fn delete(db: &Connection, session_id: &str) -> Result<(), StoreError> {
    db.execute("DELETE FROM session_meta WHERE session_id=?", [session_id])
        .map(|_| ())
        .map_err(|e| e.to_string())
}

impl SessionStore {
    /// The metadata of a conversation; all fields absent when none was saved.
    pub fn session_meta(&self, session_id: &str) -> Result<SessionMeta, StoreError> {
        let db = self.db.lock().map_err(|_| "session store poisoned")?;
        self.load_meta(&db, session_id)
    }

    /// Change the metadata of a conversation in one transaction. Nothing is
    /// saved when `change` fails.
    pub fn update_session_meta<T>(
        &self,
        session_id: &str,
        change: impl FnOnce(&mut SessionMeta) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let mut db = self.db.lock().map_err(|_| "session store poisoned")?;
        let tx = db.transaction().map_err(|e| e.to_string())?;
        let mut meta = self.load_meta(&tx, session_id)?;
        let result = change(&mut meta)?;
        self.save_meta(&tx, session_id, &meta)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(result)
    }

    pub(crate) fn save_meta(
        &self,
        db: &Connection,
        session_id: &str,
        meta: &SessionMeta,
    ) -> Result<(), StoreError> {
        let plain = zeroize::Zeroizing::new(serde_json::to_vec(meta).map_err(|e| e.to_string())?);
        let sealed = Domain::SessionMeta.seal_record(
            &cipher(self.key()?.expose())?,
            session_id,
            session_id,
            &plain,
        )?;
        db.execute(
            "INSERT INTO session_meta(session_id,payload) VALUES(?1,?2)
             ON CONFLICT(session_id) DO UPDATE SET payload=excluded.payload",
            params![session_id, sealed],
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    }

    pub(crate) fn load_meta(
        &self,
        db: &Connection,
        session_id: &str,
    ) -> Result<SessionMeta, StoreError> {
        // Fails while the vault is locked, whether or not a record exists.
        let cipher = cipher(self.key()?.expose())?;
        let sealed: Option<Option<Vec<u8>>> = db
            .query_row(
                "SELECT m.payload FROM sessions s LEFT JOIN session_meta m ON m.session_id=s.id
                 WHERE s.id=?",
                [session_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(sealed) = sealed.ok_or("session not found")? else {
            return Ok(SessionMeta::default());
        };
        let plain = Domain::SessionMeta.open_record(&cipher, session_id, session_id, &sealed)?;
        serde_json::from_slice(&plain).map_err(|_| "invalid encrypted session metadata".into())
    }
}
