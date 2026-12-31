//! Spaces in the native record database, sealed like conversations.
use super::{
    MAX_SPACES, Space, SpaceChange, SpaceDetail, SpaceError, SpaceList,
    members::{members, require_no_run},
};
use crate::{
    SessionDetail, SessionStore, StoreError, digest, id as new_id, now,
    sealed::{Domain, cipher},
};
use aidex_vault::VaultState;
use chacha20poly1305::XChaCha20Poly1305;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use std::collections::HashMap;
use zeroize::Zeroizing;

/// Create the tables, which older builds neither create nor read, and drop the
/// membership of conversations such a build deleted. `space_sources` and
/// `space_memory` have no methods yet; their rows go with their space.
pub(crate) fn prepare(db: &Connection) -> Result<(), StoreError> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS spaces(id TEXT PRIMARY KEY,payload BLOB NOT NULL);
         CREATE TABLE IF NOT EXISTS space_members(session_id TEXT PRIMARY KEY,space_id TEXT NOT NULL);
         CREATE INDEX IF NOT EXISTS space_members_by_space ON space_members(space_id);
         CREATE TABLE IF NOT EXISTS space_sources(id TEXT PRIMARY KEY,space_id TEXT NOT NULL,payload BLOB NOT NULL,blob TEXT);
         CREATE TABLE IF NOT EXISTS space_memory(id TEXT PRIMARY KEY,space_id TEXT NOT NULL,payload BLOB NOT NULL);
         DELETE FROM space_members WHERE session_id NOT IN (SELECT id FROM sessions);",
    )
    .map_err(|e| e.to_string())
}

/// What becomes of the conversations of a space that is deleted.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceConversations {
    /// They stay, in no space.
    Keep,
    /// They are deleted too, which the caller confirms with the fingerprint of
    /// exactly these conversations.
    Delete,
}

#[derive(Debug)]
pub struct DeletedSpace {
    /// How many conversations stay.
    pub kept: usize,
    /// The deleted conversations without their histories: what else is kept for
    /// them elsewhere can go too.
    pub deleted: Vec<SessionDetail>,
}

pub(super) fn exists(db: &Connection, id: &str) -> Result<(), StoreError> {
    let found: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM spaces WHERE id=?)",
            [id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    if !found {
        return Err("space not found".into());
    }
    Ok(())
}

fn open(cipher: &XChaCha20Poly1305, id: &str, sealed: &[u8]) -> Result<Space, StoreError> {
    let plain = Domain::Space.open_record(cipher, id, id, sealed)?;
    let space: Space = serde_json::from_slice(&plain).map_err(|_| "invalid encrypted space")?;
    if space.id != id {
        return Err("space identity mismatch".into());
    }
    Ok(space)
}

fn load(db: &Connection, cipher: &XChaCha20Poly1305, id: &str) -> Result<Space, SpaceError> {
    let sealed: Vec<u8> = db
        .query_row("SELECT payload FROM spaces WHERE id=?", [id], |row| {
            row.get(0)
        })
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "space not found".to_owned())?;
    open(cipher, id, &sealed).map_err(|_| SpaceError::Unreadable)
}

fn save(db: &Connection, cipher: &XChaCha20Poly1305, space: &Space) -> Result<(), StoreError> {
    let plain = Zeroizing::new(serde_json::to_vec(space).map_err(|e| e.to_string())?);
    let sealed = Domain::Space.seal_record(cipher, &space.id, &space.id, &plain)?;
    db.execute(
        "INSERT INTO spaces(id,payload) VALUES(?1,?2)
         ON CONFLICT(id) DO UPDATE SET payload=excluded.payload",
        params![space.id, sealed],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// The sealed spaces, newest first.
fn rows(db: &Connection) -> Result<Vec<(String, Vec<u8>)>, StoreError> {
    let mut statement = db
        .prepare("SELECT id,payload FROM spaces ORDER BY id DESC")
        .map_err(|e| e.to_string())?;
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .and_then(Iterator::collect)
        .map_err(|e| e.to_string())
}

/// Refuse the name of `space` when another space has it. A space that cannot be
/// read has none.
fn require_own_name(
    db: &Connection,
    cipher: &XChaCha20Poly1305,
    space: &Space,
) -> Result<(), SpaceError> {
    for (id, sealed) in rows(db)? {
        if id != space.id
            && open(cipher, &id, &sealed).is_ok_and(|other| other.has_name(&space.name))
        {
            return Err(SpaceError::NameTaken);
        }
    }
    Ok(())
}

fn delete_fingerprint(space_id: &str, conversations: &[String]) -> String {
    digest(format!("space-delete\0{space_id}\0{}", conversations.join("\0")).as_bytes())
}

/// What callers get: the space without fields only a newer build understands.
fn detail(db: &Connection, mut space: Space) -> Result<SpaceDetail, StoreError> {
    let conversations = members(db, &space.id)?;
    space.unknown.clear();
    space.defaults.unknown.clear();
    Ok(SpaceDetail {
        delete_fingerprint: delete_fingerprint(&space.id, &conversations),
        conversations: conversations.len(),
        space,
    })
}

impl SessionStore {
    fn space_cipher(&self) -> Result<XChaCha20Poly1305, StoreError> {
        cipher(self.key()?.expose())
    }

    /// Fail unless the vault is unlocked, without making a record key in a vault
    /// that has none: reading does not write.
    fn require_unlocked(&self) -> Result<(), StoreError> {
        if self.vault.status().state != VaultState::Unlocked {
            self.key()?;
        }
        Ok(())
    }

    /// Every space, newest first. One that cannot be read is only named by its
    /// id and does not stop the list.
    pub fn list_spaces(&self) -> Result<SpaceList, SpaceError> {
        self.require_unlocked()?;
        let db = self
            .db
            .lock()
            .map_err(|_| "session store poisoned".to_owned())?;
        let rows = rows(&db)?;
        let mut list = SpaceList::default();
        if rows.is_empty() {
            return Ok(list);
        }
        let cipher = self.space_cipher()?;
        let counts: HashMap<String, usize> = db
            .prepare("SELECT space_id,COUNT(*) FROM space_members GROUP BY space_id")
            .and_then(|mut statement| {
                statement
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect()
            })
            .map_err(|e| e.to_string())?;
        for (id, sealed) in rows {
            match open(&cipher, &id, &sealed) {
                Ok(space) => {
                    let conversations = counts.get(&id).copied().unwrap_or(0);
                    list.spaces.push(space.summary(conversations));
                }
                Err(_) => list.unreadable.push(id),
            }
        }
        Ok(list)
    }

    pub fn space(&self, id: &str) -> Result<SpaceDetail, SpaceError> {
        self.require_unlocked()?;
        let db = self
            .db
            .lock()
            .map_err(|_| "session store poisoned".to_owned())?;
        exists(&db, id)?;
        let space = load(&db, &self.space_cipher()?, id)?;
        Ok(detail(&db, space)?)
    }

    /// A new space. Its name is required.
    pub fn create_space(&self, mut change: SpaceChange) -> Result<SpaceDetail, SpaceError> {
        let cipher = self.space_cipher()?;
        change.name.get_or_insert_default();
        let mut space = Space::blank(new_id("spc")?, now());
        space.apply(change)?;
        let mut db = self
            .db
            .lock()
            .map_err(|_| "session store poisoned".to_owned())?;
        let tx = db.transaction().map_err(|e| e.to_string())?;
        let spaces: usize = tx
            .query_row("SELECT COUNT(*) FROM spaces", [], |row| row.get(0))
            .map_err(|e| e.to_string())?;
        if spaces >= MAX_SPACES {
            return Err(SpaceError::TooMany);
        }
        require_own_name(&tx, &cipher, &space)?;
        save(&tx, &cipher, &space)?;
        let detail = detail(&tx, space)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(detail)
    }

    /// Change a space the caller read at `expected_revision`. A change that sets
    /// nothing new leaves the revision.
    pub fn update_space(
        &self,
        id: &str,
        expected_revision: u64,
        change: SpaceChange,
    ) -> Result<SpaceDetail, SpaceError> {
        self.edit_space(id, |tx, cipher, space| {
            if space.revision != expected_revision {
                return Err(SpaceError::Changed {
                    revision: space.revision,
                });
            }
            let before = space.clone();
            space.apply(change)?;
            if space.name != before.name {
                require_own_name(tx, cipher, space)?;
            }
            if *space != before {
                space.revision += 1;
                space.updated_at = now();
            }
            Ok(())
        })
    }

    /// Archive a space or bring it back. Its conversations and its revision stay
    /// as they are.
    pub fn archive_space(&self, id: &str, archived: bool) -> Result<SpaceDetail, SpaceError> {
        self.edit_space(id, |_, _, space| {
            space.archived_at = archived.then(|| space.archived_at.unwrap_or_else(now));
            Ok(())
        })
    }

    /// Save what `edit` makes of a space, or nothing when it fails.
    fn edit_space(
        &self,
        id: &str,
        edit: impl FnOnce(&Connection, &XChaCha20Poly1305, &mut Space) -> Result<(), SpaceError>,
    ) -> Result<SpaceDetail, SpaceError> {
        let cipher = self.space_cipher()?;
        let mut db = self
            .db
            .lock()
            .map_err(|_| "session store poisoned".to_owned())?;
        let tx = db.transaction().map_err(|e| e.to_string())?;
        let mut space = load(&tx, &cipher, id)?;
        let before = space.clone();
        edit(&tx, &cipher, &mut space)?;
        if space != before {
            save(&tx, &cipher, &space)?;
        }
        let detail = detail(&tx, space)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(detail)
    }

    /// Delete a space, its sources and its memory. Its conversations stay unless
    /// `conversations` says otherwise and `fingerprint` is the current
    /// [`SpaceDetail::delete_fingerprint`]. Everything goes in one transaction,
    /// or nothing does. The space itself is not read, so a damaged one can be
    /// deleted.
    pub fn delete_space(
        &self,
        id: &str,
        conversations: SpaceConversations,
        fingerprint: Option<&str>,
    ) -> Result<DeletedSpace, SpaceError> {
        self.key()?;
        let mut db = self
            .db
            .lock()
            .map_err(|_| "session store poisoned".to_owned())?;
        let tx = db.transaction().map_err(|e| e.to_string())?;
        exists(&tx, id)?;
        let members = members(&tx, id)?;
        require_no_run(
            &tx,
            "session_id IN (SELECT session_id FROM space_members WHERE space_id=?)",
            id,
        )?;
        let mut deleted = vec![];
        if conversations == SpaceConversations::Delete && !members.is_empty() {
            if fingerprint != Some(delete_fingerprint(id, &members).as_str()) {
                return Err(SpaceError::Unconfirmed {
                    conversations: members.len(),
                });
            }
            for member in &members {
                deleted.push(self.delete_in(&tx, member)?);
            }
        }
        for table in ["space_members", "space_sources", "space_memory"] {
            tx.execute(&format!("DELETE FROM {table} WHERE space_id=?"), [id])
                .map_err(|e| e.to_string())?;
        }
        tx.execute("DELETE FROM spaces WHERE id=?", [id])
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        drop(db);
        Ok(DeletedSpace {
            kept: members.len() - deleted.len(),
            deleted: deleted
                .into_iter()
                .map(|session| self.remove_files(session))
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aidex_vault::{KdfParams, SecretString, VaultService, VaultServiceConfig};
    use serde_json::json;
    use std::sync::Arc;

    #[test]
    fn fields_of_a_newer_build_are_kept_and_not_answered() {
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
        let change = |settings| serde_json::from_value::<SpaceChange>(settings).unwrap();
        let id = store
            .create_space(change(json!({"name": "Space"})))
            .unwrap()
            .space
            .id;
        let stored = || {
            let db = store.db.lock().unwrap();
            let space = load(&db, &store.space_cipher().unwrap(), &id).unwrap();
            serde_json::to_value(space).unwrap()
        };
        // Written by a newer build: more fields, and a color this one lacks.
        let mut newer = stored();
        newer["starters"] = json!(["Plan the week"]);
        newer["color"] = json!("chart-9");
        newer["defaults"]["effort"] = json!("high");
        {
            let db = store.db.lock().unwrap();
            let space = serde_json::from_value(newer.clone()).unwrap();
            save(&db, &store.space_cipher().unwrap(), &space).unwrap();
        }

        let answer = serde_json::to_value(store.space(&id).unwrap()).unwrap();
        assert_eq!(answer["color"], "chart-9");
        assert!(answer.get("starters").is_none());
        assert!(answer["defaults"].get("effort").is_none());

        let settings = json!({"name": "Renamed", "defaults": {"mode": "plan"}});
        store.update_space(&id, 1, change(settings)).unwrap();
        newer["name"] = json!("Renamed");
        newer["defaults"]["mode"] = json!("plan");
        newer["revision"] = json!(2);
        let mut kept = stored();
        kept["updated_at"] = newer["updated_at"].clone();
        assert_eq!(kept, newer);
    }
}
