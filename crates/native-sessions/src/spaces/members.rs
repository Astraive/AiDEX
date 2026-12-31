//! Which conversation is in which space. A conversation is in one space at
//! most. Only ids are stored, beside the conversations, so a conversation says
//! nothing about its space and an older build keeps reading it.
use super::{SpaceError, store::exists};
use crate::{SessionConfig, SessionDetail, SessionStore, SessionSummary, StoreError};
use rusqlite::{Connection, OptionalExtension, params};

/// The conversations of a space, oldest first.
pub(crate) fn members(db: &Connection, space_id: &str) -> Result<Vec<String>, StoreError> {
    let mut statement = db
        .prepare("SELECT session_id FROM space_members WHERE space_id=? ORDER BY session_id")
        .map_err(|e| e.to_string())?;
    statement
        .query_map([space_id], |row| row.get(0))
        .and_then(Iterator::collect)
        .map_err(|e| e.to_string())
}

/// Part of deleting a conversation.
pub(crate) fn remove_member(db: &Connection, session_id: &str) -> Result<(), StoreError> {
    db.execute("DELETE FROM space_members WHERE session_id=?", [session_id])
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Put `copy`, a new conversation, in the space of `source`, if it is in one.
pub(crate) fn copy_membership(db: &Connection, source: &str, copy: &str) -> Result<(), StoreError> {
    db.execute(
        "INSERT INTO space_members(session_id,space_id)
         SELECT ?2,space_id FROM space_members WHERE session_id=?1",
        params![source, copy],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Refuse a change of membership while a run may still read what its space
/// says. `condition` picks the conversations out of `runs` with one parameter.
pub(super) fn require_no_run(
    db: &Connection,
    condition: &str,
    parameter: &str,
) -> Result<(), SpaceError> {
    let active: bool = db
        .query_row(
            &format!(
                "SELECT EXISTS(SELECT 1 FROM runs
                 WHERE status IN ('pending','running','waiting_approval') AND {condition})"
            ),
            [parameter],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    if active {
        return Err(SpaceError::RunActive);
    }
    Ok(())
}

impl SessionStore {
    /// A new conversation that is in the space from the start.
    pub fn create_in_space(
        &self,
        space_id: &str,
        configuration: SessionConfig,
    ) -> Result<SessionDetail, StoreError> {
        self.create_with(configuration, |db, session_id| {
            exists(db, space_id)?;
            db.execute(
                "INSERT INTO space_members(session_id,space_id) VALUES(?1,?2)",
                params![session_id, space_id],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
        })
    }

    /// Put a conversation in a space, taking it out of the one it is in. Neither
    /// its configuration nor its history changes.
    pub fn add_to_space(
        &self,
        space_id: &str,
        session_id: &str,
    ) -> Result<SessionSummary, SpaceError> {
        self.change_member(space_id, session_id, true)
    }

    /// Take a conversation out of a space. One that is not in it stays where it
    /// is.
    pub fn remove_from_space(
        &self,
        space_id: &str,
        session_id: &str,
    ) -> Result<SessionSummary, SpaceError> {
        self.change_member(space_id, session_id, false)
    }

    fn change_member(
        &self,
        space_id: &str,
        session_id: &str,
        member: bool,
    ) -> Result<SessionSummary, SpaceError> {
        // Membership itself is not sealed, but it changes only while the vault
        // is unlocked.
        self.key()?;
        let mut db = self
            .db
            .lock()
            .map_err(|_| "session store poisoned".to_owned())?;
        let tx = db.transaction().map_err(|e| e.to_string())?;
        exists(&tx, space_id)?;
        let current: Option<String> = tx
            .query_row(
                "SELECT space_id FROM space_members WHERE session_id=?",
                [session_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if (current.as_deref() == Some(space_id)) != member {
            require_no_run(&tx, "session_id=?", session_id)?;
            let change = if member {
                "INSERT INTO space_members(session_id,space_id) VALUES(?1,?2)
                 ON CONFLICT(session_id) DO UPDATE SET space_id=excluded.space_id"
            } else {
                "DELETE FROM space_members WHERE session_id=?1 AND space_id=?2"
            };
            tx.execute(change, params![session_id, space_id])
                .map_err(|e| e.to_string())?;
        }
        // Fails, with the change undone, for a conversation that does not exist.
        let summary = self.summary_in(&tx, session_id)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(summary)
    }
}
