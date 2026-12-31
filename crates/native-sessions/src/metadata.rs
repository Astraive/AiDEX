//! The changes a user makes to a conversation from a list: its title, and
//! whether it is archived, snoozed, settled or read.
use crate::{MetaCommand, SessionMeta, SessionStore, SessionSummary, StoreError, digest, now};

/// Longest title a conversation keeps.
pub const MAX_TITLE_BYTES: usize = 512;
/// How many applied commands a conversation remembers.
const REMEMBERED_COMMANDS: usize = 64;

/// One change to a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MetaChange {
    Rename(String),
    Pin(bool),
    Archive,
    Unarchive,
    /// Snooze until this time (Unix milliseconds); `None` wakes it.
    Snooze(Option<u64>),
    Settle(bool),
    MarkRead {
        unread: bool,
    },
}

impl SessionStore {
    /// Apply `change` once for `command_id` and return the conversation's list
    /// entry. Repeating a command changes nothing, even after later changes;
    /// the same id with other arguments is refused.
    pub fn change_conversation(
        &self,
        session_id: &str,
        command_id: &str,
        change: &MetaChange,
    ) -> Result<SessionSummary, StoreError> {
        if command_id.is_empty() || command_id.len() > 128 {
            return Err("invalid: command_id must be 1-128 bytes".into());
        }
        let fingerprint = digest(format!("{change:?}").as_bytes());
        let mut db = self.db.lock().map_err(|_| "session store poisoned")?;
        let tx = db.transaction().map_err(|e| e.to_string())?;
        let meta = self.load_meta(&tx, session_id)?;
        if let Some(applied) = meta.commands.iter().find(|c| c.id == command_id) {
            if applied.fingerprint != fingerprint {
                return Err("command id reused with different arguments".into());
            }
            return self.summary_in(&tx, session_id);
        }
        let time = now();
        let mut meta: SessionMeta = meta;
        match change {
            MetaChange::Rename(title) => {
                let title = title.trim();
                if title.is_empty()
                    || title.len() > MAX_TITLE_BYTES
                    || title.chars().any(char::is_control)
                {
                    return Err("invalid: a title is one line of 1-512 bytes".into());
                }
                let mut session = self.load(&tx, session_id)?;
                session.configuration.title = title.to_owned();
                self.save(&tx, &session)?;
            }
            MetaChange::Pin(pinned) => {
                let mut session = self.load(&tx, session_id)?;
                session.pinned = *pinned;
                self.save(&tx, &session)?;
            }
            MetaChange::Archive => meta.archived_at = meta.archived_at.or(Some(time)),
            MetaChange::Unarchive => meta.archived_at = None,
            MetaChange::Snooze(Some(until)) => {
                if *until <= time {
                    return Err("invalid: a snooze must end in the future".into());
                }
                meta.snoozed_until = Some(*until);
                meta.settled_at = None;
            }
            MetaChange::Snooze(None) => meta.snoozed_until = None,
            MetaChange::Settle(true) => {
                meta.settled_at = meta.settled_at.or(Some(time));
                meta.snoozed_until = None;
                meta.unread = Some(false);
            }
            MetaChange::Settle(false) => meta.settled_at = None,
            MetaChange::MarkRead { unread } => meta.unread = Some(*unread),
        }
        meta.commands.push(MetaCommand {
            id: command_id.to_owned(),
            fingerprint,
        });
        let surplus = meta.commands.len().saturating_sub(REMEMBERED_COMMANDS);
        meta.commands.drain(..surplus);
        self.save_meta(&tx, session_id, &meta)?;
        let summary = self.summary_in(&tx, session_id)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(summary)
    }
}
