//! The file of an OMP conversation: one JSON object per line. The first names
//! the title in newer files, the next the folders the conversation works in,
//! as absolute paths, and each later one is an entry OMP adds at the end.
//!
//! OMP works in the folder a conversation names. The file is replaced as a
//! whole, and only while no process has it open.
use crate::{protocol::uuid, state::error};
use aidex_core::Timestamp;
use aidex_native_sessions::RuntimeError;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, BufRead, BufReader, BufWriter, Write},
    path::Path,
};
fn unavailable(_: io::Error) -> RuntimeError {
    error(
        "state_unavailable",
        "The OMP conversation cannot be written to the drive",
    )
}
fn unreadable() -> RuntimeError {
    error(
        "resume_unavailable",
        "The saved OMP conversation cannot be continued",
    )
}
/// Write an empty conversation in `workspace` and return its id.
pub(super) fn seed(file: &Path, workspace: &str) -> Result<String, RuntimeError> {
    let id = uuid();
    let header = json!({
        "type": "session",
        "version": 3,
        "id": id,
        "timestamp": Timestamp::now(),
        "cwd": workspace,
    });
    fs::write(file, format!("{header}\n")).map_err(unavailable)?;
    Ok(id)
}
/// A conversation file read up to its first entry.
struct Conversation {
    title: Option<Vec<u8>>,
    header: Value,
    id: String,
    entries: BufReader<fs::File>,
}
impl Conversation {
    fn read(file: &Path) -> Result<Self, RuntimeError> {
        let mut entries = BufReader::new(fs::File::open(file).map_err(|_| unreadable())?);
        let mut line = || -> Result<(Vec<u8>, Value), RuntimeError> {
            let mut line = vec![];
            entries
                .read_until(b'\n', &mut line)
                .map_err(|_| unreadable())?;
            let value = serde_json::from_slice(&line).map_err(|_| unreadable())?;
            Ok((line, value))
        };
        let (first, value) = line()?;
        let (title, header) = if value["type"] == "title" {
            (Some(first), line()?.1)
        } else {
            (None, value)
        };
        let id = header["id"].as_str().filter(|id| !id.is_empty());
        let id = id.ok_or_else(unreadable)?.to_owned();
        if header["type"] != "session" {
            return Err(unreadable());
        }
        Ok(Self {
            title,
            header,
            id,
            entries,
        })
    }
    /// The next entry with its line end. The start of one that OMP was
    /// writing when it was stopped does not count.
    fn next(&mut self) -> Result<Option<Vec<u8>>, RuntimeError> {
        let mut line = vec![];
        self.entries
            .read_until(b'\n', &mut line)
            .map_err(|_| unreadable())?;
        Ok(line.ends_with(b"\n").then_some(line))
    }
}
/// Digest of the conversation's id and entries. It says nothing about its
/// folders or title, so it stays the same when the drive moves.
fn start(id: &str) -> Sha256 {
    let mut sum = Sha256::new();
    sum.update(id.as_bytes());
    sum.update(b"\n");
    sum
}
fn text(sum: &Sha256) -> String {
    format!("{:x}", sum.clone().finalize())
}
pub(super) fn digest(file: &Path) -> Result<String, RuntimeError> {
    let mut conversation = Conversation::read(file)?;
    let mut sum = start(&conversation.id);
    while let Some(entry) = conversation.next()? {
        sum.update(&entry);
    }
    Ok(text(&sum))
}
/// Make the conversation continue in `workspace` from the point `digest` was
/// taken at, and return its id. Entries after that point belong to a run whose
/// messages AiDEX sends again, so they go, unless `keep_later`.
pub(super) fn reopen(
    file: &Path,
    digest: &str,
    keep_later: bool,
    workspace: &str,
) -> Result<String, RuntimeError> {
    let mut conversation = Conversation::read(file)?;
    let (mut sum, mut entries, mut length) = (start(&conversation.id), 0, 0u64);
    let mut kept = (text(&sum) == digest).then_some(0);
    while let Some(entry) = conversation.next()? {
        sum.update(&entry);
        entries += 1;
        length += entry.len() as u64;
        if text(&sum) == digest {
            kept = Some(entries);
        }
    }
    let Some(mut kept) = kept else {
        return Err(unreadable());
    };
    if keep_later {
        kept = entries;
    }
    let mut conversation = Conversation::read(file)?;
    if conversation.header["cwd"] != workspace {
        return Err(unreadable());
    }
    let header = conversation.header.clone();
    let head = conversation.title.as_ref().map_or(0, Vec::len) as u64;
    let whole = fs::metadata(file).map_err(|_| unreadable())?.len();
    if kept == entries {
        let line = serde_json::to_vec(&header).unwrap_or_default().len() as u64;
        // Nothing after the last whole entry either.
        if head + line + 1 + length == whole {
            return Ok(conversation.id);
        }
    }
    let staged = file.with_extension("jsonl.new");
    let mut out = BufWriter::new(fs::File::create(&staged).map_err(unavailable)?);
    let mut write = |bytes: &[u8]| out.write_all(bytes).map_err(unavailable);
    if let Some(title) = &conversation.title {
        write(title)?;
    }
    write(format!("{header}\n").as_bytes())?;
    for _ in 0..kept {
        write(&conversation.next()?.ok_or_else(unreadable)?)?;
    }
    let out = out.into_inner().map_err(|e| unavailable(e.into_error()))?;
    out.sync_all().map_err(unavailable)?;
    drop(out);
    let id = std::mem::take(&mut conversation.id);
    // Windows does not replace a file that is open.
    drop(conversation);
    fs::rename(&staged, file).map_err(unavailable)?;
    Ok(id)
}
#[cfg(test)]
mod tests {
    use super::*;
    const ENTRIES: [&str; 3] = [
        r#"{"type":"message","id":"a","parentId":null}"#,
        r#"{"type":"message","id":"b","parentId":"a"}"#,
        r#"{"type":"message","id":"c","parentId":"b"}"#,
    ];
    /// A conversation the way OMP writes one, with `entries` and `after` them.
    fn conversation(
        folder: &Path,
        header: &Value,
        entries: usize,
        after: &str,
    ) -> std::path::PathBuf {
        let file = folder.join("aidex.jsonl");
        let mut text = format!("{:<255}\n{header}\n", r#"{"type":"title","title":"Work"}"#);
        for entry in &ENTRIES[..entries] {
            text.push_str(&format!("{entry}\n"));
        }
        fs::write(&file, text + after).unwrap();
        file
    }
    fn header(cwd: &str) -> Value {
        json!({"type":"session","version":3,"id":"id-1","cwd":cwd,"titleSource":"auto"})
    }
    fn lines(file: &Path) -> Vec<String> {
        let text = fs::read_to_string(file).unwrap();
        assert!(text.ends_with('\n'));
        text.lines().map(str::to_owned).collect()
    }
    #[test]
    fn only_a_recovered_run_keeps_what_came_after_the_saved_point() {
        let folder = tempfile::tempdir().unwrap();
        let saved = digest(&conversation(folder.path(), &header("/w"), 1, "")).unwrap();
        let cut = r#"{"type":"mess"#;
        let file = conversation(folder.path(), &header("/w"), 3, cut);
        reopen(&file, &saved, true, "/w").unwrap();
        assert_eq!(lines(&file)[2..], ENTRIES);
        reopen(&file, &saved, false, "/w").unwrap();
        assert_eq!(lines(&file)[2..], ENTRIES[..1]);
        assert_eq!(digest(&file).unwrap(), saved);
    }
    #[test]
    fn a_conversation_that_is_not_the_saved_one_is_refused_and_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let mut other = header("/w");
        other["id"] = json!("id-2");
        let saved = digest(&conversation(folder.path(), &other, 2, "")).unwrap();
        let file = conversation(folder.path(), &header("/w"), 3, "");
        let before = lines(&file);
        let refused = |saved: &str| reopen(&file, saved, true, "/w").unwrap_err().code;
        assert_eq!(refused(&saved), "resume_unavailable");
        assert_eq!(refused(""), "resume_unavailable");
        assert_eq!(lines(&file), before);
        for broken in ["", "{", "{}\n", "{\"type\":\"session\",\"id\":\"\"}\n"] {
            fs::write(&file, broken).unwrap();
            assert_eq!(digest(&file).unwrap_err().code, "resume_unavailable");
        }
    }
}
