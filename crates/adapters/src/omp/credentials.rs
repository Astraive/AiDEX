//! Credentials OMP is given stay in the vault. A provider's key reaches OMP as
//! an environment variable of its process and nothing else. The commands of
//! the agent see that variable too and can print it, and OMP saves what they
//! print, so AiDEX takes the key out of the files again. OMP's own database
//! for credentials is kept empty, because OMP does not encrypt it.
//!
//! A key is found as it was given and as JSON writes it. AiDEX does not find
//! one a program wrote in another form.
use super::home::files;
use rusqlite::{Connection, OpenFlags};
use std::{
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
    time::Duration,
};
use zeroize::Zeroizing;
/// A shorter value is no secret, and it could be a part of any text.
const SHORTEST: usize = 8;
/// Overwrite each of `secrets` in the files below `folder` with as many
/// asterisks. Returns whether none is left.
pub(super) fn mask(folder: &Path, secrets: &[Zeroizing<String>]) -> bool {
    let mut wanted: Vec<Zeroizing<Vec<u8>>> = vec![];
    for secret in secrets.iter().filter(|secret| secret.len() >= SHORTEST) {
        wanted.push(Zeroizing::new(secret.as_bytes().to_vec()));
        let encoded = Zeroizing::new(serde_json::to_vec(secret.as_str()).unwrap_or_default());
        let encoded = encoded.get(1..encoded.len().saturating_sub(1));
        if let Some(encoded) = encoded.filter(|text| *text != secret.as_bytes()) {
            wanted.push(Zeroizing::new(encoded.to_vec()));
        }
    }
    wanted.is_empty()
        || files(folder)
            .iter()
            .all(|file| mask_file(file, &wanted).is_ok())
}
fn mask_file(path: &Path, wanted: &[Zeroizing<Vec<u8>>]) -> io::Result<()> {
    const PIECE: usize = 1024 * 1024;
    let overlap = wanted.iter().map(|w| w.len()).max().unwrap_or(1) - 1;
    let mut file = fs::File::open(path)?;
    // Opened for writing only when there is something to write.
    let mut target: Option<fs::File> = None;
    let mut buffer = Zeroizing::new(vec![0; PIECE + overlap]);
    let (mut start, mut held) = (0u64, 0);
    loop {
        let read = file.read(&mut buffer[held..])?;
        if read == 0 {
            return target.map_or(Ok(()), |file| file.sync_all());
        }
        let filled = held + read;
        for secret in wanted {
            let mut from = 0;
            while let Some(at) = find(&buffer[from..filled], secret) {
                let at = from + at;
                let file = match &mut target {
                    Some(file) => file,
                    None => target.insert(fs::OpenOptions::new().write(true).open(path)?),
                };
                buffer[at..at + secret.len()].fill(b'*');
                file.seek(SeekFrom::Start(start + at as u64))?;
                file.write_all(&buffer[at..at + secret.len()])?;
                from = at + secret.len();
            }
        }
        // The end can hold the beginning of one.
        held = overlap.min(filled);
        buffer.copy_within(filled - held..filled, 0);
        start += (filled - held) as u64;
    }
}
fn find(text: &[u8], wanted: &[u8]) -> Option<usize> {
    let first = *wanted.first()?;
    let mut from = 0;
    while let Some(at) = text[from..].iter().position(|byte| *byte == first) {
        let at = from + at;
        if text.len() - at < wanted.len() {
            return None;
        }
        if text[at..].starts_with(wanted) {
            return Some(at);
        }
        from = at + 1;
    }
    None
}
/// Empty OMP's credential table and overwrite what was in it. A database that
/// is missing or not OMP's has none.
pub(super) fn clear(database: &Path) -> bool {
    if !database.is_file() {
        return true;
    }
    let clear = || -> rusqlite::Result<()> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let database = Connection::open_with_flags(database, flags)?;
        database.busy_timeout(Duration::from_secs(2))?;
        let table = "SELECT count(*) FROM sqlite_master WHERE name = 'auth_credentials'";
        let mut rows: i64 = database.query_row(table, [], |row| row.get(0))?;
        if rows > 0 {
            let count = "SELECT count(*) FROM auth_credentials";
            rows = database.query_row(count, [], |row| row.get(0))?;
        }
        if rows > 0 {
            database.execute_batch(
                "PRAGMA secure_delete = ON; DELETE FROM auth_credentials; \
                 PRAGMA wal_checkpoint(TRUNCATE);",
            )?;
        }
        Ok(())
    };
    clear().is_ok()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn secret(text: &str) -> Vec<Zeroizing<String>> {
        vec![Zeroizing::new(text.into())]
    }
    #[test]
    fn a_printed_key_is_taken_out_of_every_file() {
        let folder = tempfile::tempdir().unwrap();
        let key = "key-with-\"quotes\"-1234";
        let line = serde_json::json!({"text": format!("KEY={key}\n")}).to_string();
        // Across the end of the first piece that is read.
        let long = format!("{}{key}{key} end", "x".repeat(1024 * 1024 - 5));
        fs::create_dir(folder.path().join("outputs")).unwrap();
        fs::write(folder.path().join("a.jsonl"), &line).unwrap();
        fs::write(folder.path().join("outputs/0.log"), &long).unwrap();
        assert!(mask(folder.path(), &secret(key)));
        let text = fs::read_to_string(folder.path().join("a.jsonl")).unwrap();
        assert_eq!(text.len(), line.len());
        let text: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(!text.to_string().contains("quotes"));
        assert!(text["text"].as_str().unwrap().starts_with("KEY=***"));
        let text = fs::read_to_string(folder.path().join("outputs/0.log")).unwrap();
        assert_eq!(text.len(), long.len());
        assert!(!text.contains("quotes"));
        assert!(text.starts_with("xxx") && text.ends_with("** end"));
    }
    #[test]
    fn a_value_too_short_to_be_a_key_changes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("a.jsonl"), "{\"type\":\"none\"}").unwrap();
        assert!(mask(folder.path(), &secret("none")));
        let text = fs::read_to_string(folder.path().join("a.jsonl")).unwrap();
        assert_eq!(text, "{\"type\":\"none\"}");
    }
    #[test]
    fn the_credential_table_ends_up_empty_and_overwritten() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("agent.db");
        assert!(clear(&path));
        assert!(!path.exists());
        let database = Connection::open(&path).unwrap();
        database
            .execute_batch(
                "PRAGMA journal_mode = WAL;
                 CREATE TABLE auth_credentials (id INTEGER PRIMARY KEY, data TEXT);
                 CREATE TABLE other (data TEXT);
                 INSERT INTO other VALUES ('stays');
                 INSERT INTO auth_credentials (data) VALUES ('opaqueRefreshCredential');",
            )
            .unwrap();
        drop(database);
        assert!(clear(&path));
        for file in files(folder.path()) {
            let bytes = fs::read(&file).unwrap();
            assert!(find(&bytes, b"opaqueRefreshCredential").is_none());
        }
        let database = Connection::open(&path).unwrap();
        let read = |sql| database.query_row(sql, [], |row| row.get::<_, i64>(0));
        assert_eq!(read("SELECT count(*) FROM auth_credentials"), Ok(0));
        assert_eq!(read("SELECT count(*) FROM other"), Ok(1));
    }
}
