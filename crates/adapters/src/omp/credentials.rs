//! Credentials OMP is given stay in the vault. A provider's key reaches OMP as
//! an environment variable of its process and nothing else. The commands of
//! the agent see that variable too and can print it, and OMP saves what they
//! print, so AiDEX takes the key out of the files again. OMP's own database
//! for credentials is kept empty, because OMP does not encrypt it.
//!
//! The address of a proxy can have a password in it, which is treated as such a
//! key.
//!
//! A key is found as it was given and as JSON writes it. AiDEX does not find
//! one a program wrote in another form.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use rusqlite::{Connection, OpenFlags};
use std::{
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use zeroize::Zeroizing;
/// A shorter value is no secret, and it could be a part of any text.
const SHORTEST: usize = 8;
/// What gives the password in `proxy` away, the address of one: the password
/// itself and with its user, as the address and as a request to it has them.
/// The user alone is no secret, and could be a word like any other, unless it
/// is all a proxy asks for.
pub(super) fn proxy_secrets(proxy: &str) -> Vec<Zeroizing<String>> {
    let address = proxy.split_once("://").map_or(proxy, |(_, rest)| rest);
    let host = address.split('/').next().unwrap_or_default();
    let split = host.rsplit_once('@').or_else(|| address.rsplit_once('@'));
    let Some((login, _)) = split else {
        return vec![];
    };
    let plain = decoded(login);
    let mut secrets = vec![];
    for login in [login, &plain] {
        let (user, password) = login.split_once(':').unwrap_or((login, ""));
        let request = STANDARD.encode(format!("{user}:{password}"));
        let secret = if password.is_empty() { user } else { password };
        secrets.extend([request, login.to_owned(), secret.to_owned()].map(Zeroizing::new));
    }
    secrets.retain(|secret| secret.len() >= SHORTEST);
    // The longest first, so that no part of it stays.
    secrets.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    secrets.dedup();
    secrets
}
/// `text` with its `%40` and the like as what they stand for.
fn decoded(text: &str) -> Zeroizing<String> {
    let bytes = text.as_bytes();
    let mut plain = Zeroizing::new(vec![]);
    let mut at = 0;
    while at < bytes.len() {
        let code = text.get(at + 1..at + 3).filter(|_| bytes[at] == b'%');
        let code = code.and_then(|code| u8::from_str_radix(code, 16).ok());
        plain.push(code.unwrap_or(bytes[at]));
        at += if code.is_some() { 3 } else { 1 };
    }
    Zeroizing::new(String::from_utf8_lossy(&plain).into_owned())
}
/// What to look for in a file: each of `secrets` as it is and as JSON has it.
fn forms(secrets: &[Zeroizing<String>]) -> Vec<Zeroizing<Vec<u8>>> {
    let mut wanted: Vec<Zeroizing<Vec<u8>>> = vec![];
    for secret in secrets.iter().filter(|secret| secret.len() >= SHORTEST) {
        wanted.push(Zeroizing::new(secret.as_bytes().to_vec()));
        let encoded = Zeroizing::new(serde_json::to_vec(secret.as_str()).unwrap_or_default());
        let encoded = encoded.get(1..encoded.len().saturating_sub(1));
        if let Some(encoded) = encoded.filter(|text| *text != secret.as_bytes()) {
            wanted.push(Zeroizing::new(encoded.to_vec()));
        }
    }
    wanted
}
/// Overwrite each of `secrets` in `files` with as many asterisks. Returns
/// whether none is left.
pub(super) fn mask(files: &[PathBuf], secrets: &[Zeroizing<String>]) -> bool {
    let wanted = forms(secrets);
    let mut clean = true;
    for file in files.iter().filter(|_| !wanted.is_empty()) {
        match find_all(file, &wanted, true) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => clean = false,
            _ => {}
        }
    }
    clean
}
/// Whether none of `files` has one of `secrets`, for files a process still
/// writes to. One that cannot be read may have some.
pub(super) fn free_of(files: &[PathBuf], secrets: &[Zeroizing<String>]) -> bool {
    let wanted = forms(secrets);
    wanted.is_empty()
        || files
            .iter()
            .all(|file| match find_all(file, &wanted, false) {
                Ok(found) => !found,
                Err(e) => e.kind() == io::ErrorKind::NotFound,
            })
}
/// Look for `wanted` in a file and tell whether there is some; with `replace`
/// go on and overwrite all of it.
fn find_all(path: &Path, wanted: &[Zeroizing<Vec<u8>>], replace: bool) -> io::Result<bool> {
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
            return match target {
                Some(file) => file.sync_all().map(|()| true),
                None => Ok(false),
            };
        }
        let filled = held + read;
        for secret in wanted {
            let mut from = 0;
            while let Some(at) = find(&buffer[from..filled], secret) {
                if !replace {
                    return Ok(true);
                }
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
fn open(database: &Path) -> rusqlite::Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let database = Connection::open_with_flags(database, flags)?;
    database.busy_timeout(Duration::from_secs(2))?;
    Ok(database)
}
/// Have SQLite put into a database what a stopped process left beside it, and
/// remove that. Returns whether it did.
pub(super) fn settle(database: &Path) -> bool {
    let settle = || -> rusqlite::Result<i64> {
        let database = open(database)?;
        // Reading it takes back a change that was not finished.
        let table = "SELECT count(*) FROM sqlite_master";
        database.query_row(table, [], |row| row.get::<_, i64>(0))?;
        database.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))
    };
    settle() == Ok(0)
}
/// How many credentials OMP keeps in a database, which can be another's.
fn count(database: &Connection) -> rusqlite::Result<i64> {
    let table = "SELECT count(*) FROM sqlite_master WHERE name = 'auth_credentials'";
    let tables: i64 = database.query_row(table, [], |row| row.get(0))?;
    if tables == 0 {
        return Ok(0);
    }
    database.query_row("SELECT count(*) FROM auth_credentials", [], |row| {
        row.get(0)
    })
}
/// Whether OMP keeps no credential in a database it may have open.
pub(super) fn vacant(database: &Path) -> bool {
    !database.is_file()
        || open(database)
            .and_then(|open| count(&open))
            .is_ok_and(|n| n == 0)
}
/// Empty OMP's credential table and overwrite what was in it. A database that
/// is missing or not OMP's has none.
pub(super) fn clear(database: &Path) -> bool {
    if !database.is_file() {
        return true;
    }
    let clear = || -> rusqlite::Result<()> {
        let database = open(database)?;
        if count(&database)? > 0 {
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
    use super::super::home::files;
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
        // One that cannot be read does not stop the others, and one that is
        // gone keeps nothing.
        let mut all = files(folder.path()).unwrap();
        all.insert(0, folder.path().join("outputs"));
        assert!(!mask(&all, &secret(key)));
        all[0] = folder.path().join("gone");
        assert!(mask(&all, &secret(key)));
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
    fn the_password_of_a_proxy_is_known_in_each_form_it_takes() {
        let found = |proxy: &str| -> Vec<String> {
            let secrets = proxy_secrets(proxy);
            secrets.iter().map(|secret| secret.to_string()).collect()
        };
        let all = found("http://developer:p%40ss%2Fword@proxy.example:3128/");
        for secret in [
            "p%40ss%2Fword",
            "developer:p%40ss%2Fword",
            "p@ss/word",
            "developer:p@ss/word",
            "ZGV2ZWxvcGVyOnBAc3Mvd29yZA==",
        ] {
            assert!(all.iter().any(|found| found == secret), "{secret}");
        }
        assert!(!all.iter().any(|found| found == "developer"));
        assert!(all.is_sorted_by_key(|secret| std::cmp::Reverse(secret.len())));
        // Without a scheme, and with a password too short to look for alone.
        assert_eq!(
            found("developer:short@proxy.example:3128"),
            ["ZGV2ZWxvcGVyOnNob3J0", "developer:short"]
        );
        // A user without a password is what the proxy asks for.
        for proxy in ["socks5h://token-1234@proxy", "http://token-1234:@proxy/"] {
            let found = found(proxy);
            for secret in ["token-1234", "dG9rZW4tMTIzNDo="] {
                assert!(found.iter().any(|found| found == secret), "{proxy}");
            }
        }
        for none in ["", "http://proxy.example:3128", "http://me@proxy"] {
            assert!(found(none).is_empty(), "{none}");
        }
    }
    #[test]
    fn a_value_too_short_to_be_a_key_changes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("a.jsonl"), "{\"type\":\"none\"}").unwrap();
        let files = files(folder.path()).unwrap();
        assert!(mask(&files, &secret("none")));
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
        for file in files(folder.path()).unwrap() {
            let bytes = fs::read(&file).unwrap();
            assert!(find(&bytes, b"opaqueRefreshCredential").is_none());
        }
        let database = Connection::open(&path).unwrap();
        let read = |sql| database.query_row(sql, [], |row| row.get::<_, i64>(0));
        assert_eq!(read("SELECT count(*) FROM auth_credentials"), Ok(0));
        assert_eq!(read("SELECT count(*) FROM other"), Ok(1));
    }
}
