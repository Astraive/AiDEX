//! The file of an OMP conversation: one JSON object per line. The first names
//! the title in newer files, the next the folders the conversation works in,
//! as absolute paths, and each later one is an entry OMP adds at the end.
//!
//! OMP works in the folder a conversation names, even when that is an old
//! place that still exists. So before OMP opens one, AiDEX writes down where
//! the workspace is now. The file is replaced as a whole, and only while no
//! process has it open.
//!
//! Each subagent has such a file of its own, in a folder named after the one
//! that started it. OMP opens it again when somebody writes to that subagent.
use super::home::files;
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
/// Whether somebody said something in a conversation.
pub(super) fn has_messages(file: &Path) -> Result<bool, RuntimeError> {
    let mut conversation = Conversation::read(file)?;
    while let Some(entry) = conversation.next()? {
        if serde_json::from_slice::<Value>(&entry).is_ok_and(|entry| entry["type"] == "message") {
            return Ok(true);
        }
    }
    Ok(false)
}
/// What a conversation has now, and how much of it is from before the point a
/// digest was taken at.
struct Saved {
    entries: usize,
    /// How long they are together.
    length: u64,
    kept: usize,
}
fn saved(file: &Path, digest: &str) -> Result<Saved, RuntimeError> {
    let mut conversation = Conversation::read(file)?;
    let (mut sum, mut entries, mut length) = (start(&conversation.id), 0, 0);
    let mut kept = (text(&sum) == digest).then_some(0);
    while let Some(entry) = conversation.next()? {
        sum.update(&entry);
        entries += 1;
        length += entry.len() as u64;
        if text(&sum) == digest {
            kept = Some(entries);
        }
    }
    Ok(Saved {
        entries,
        length,
        kept: kept.ok_or_else(unreadable)?,
    })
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
    let saved = saved(file, digest)?;
    let kept = if keep_later {
        saved.entries
    } else {
        saved.kept
    };
    // First, so that a move that is cut short is not taken for a whole one.
    move_subagents(file, workspace)?;
    let conversation = Conversation::read(file)?;
    let header = moved(&conversation.header, workspace);
    let head = conversation.title.as_ref().map_or(0, Vec::len) as u64;
    let whole = fs::metadata(file).map_err(|_| unreadable())?.len();
    if header == conversation.header && kept == saved.entries {
        let line = serde_json::to_vec(&header).unwrap_or_default().len() as u64;
        // Nothing after the last whole entry either.
        if head + line + 1 + saved.length == whole {
            return Ok(conversation.id);
        }
    }
    let id = conversation.id.clone();
    replace(file, &header, conversation, |conversation, out| {
        for _ in 0..kept {
            let entry = conversation.next()?.ok_or_else(unreadable)?;
            out.write_all(&entry).map_err(unavailable)?;
        }
        Ok(())
    })?;
    Ok(id)
}
/// Write a copy of the conversation in `file` as it was at `digest` to `to`,
/// with an id of its own, and return that id. Its header is one OMP writes for
/// a copy: a provider can still use what it cached of the first conversation.
pub(super) fn fork(file: &Path, digest: &str, to: &Path) -> Result<String, RuntimeError> {
    let kept = saved(file, digest)?.kept;
    let mut conversation = Conversation::read(file)?;
    let id = uuid();
    let mut header = conversation.header.clone();
    header["id"] = json!(id);
    header["timestamp"] = json!(Timestamp::now());
    header["parentSession"] = json!(conversation.id);
    if !header["providerPromptCacheKey"].is_string() {
        header["providerPromptCacheKey"] = json!(conversation.id);
    }
    let mut out = BufWriter::new(fs::File::create(to).map_err(unavailable)?);
    out.write_all(conversation.title.as_deref().unwrap_or_default())
        .and_then(|()| writeln!(out, "{header}"))
        .map_err(unavailable)?;
    for _ in 0..kept {
        let entry = conversation.next()?.ok_or_else(unreadable)?;
        out.write_all(&entry).map_err(unavailable)?;
    }
    let out = out.into_inner().map_err(|e| unavailable(e.into_error()))?;
    out.sync_all().map_err(unavailable)?;
    Ok(id)
}
/// Put a file in the place of `file` that has `header` and the entries
/// `write` takes over.
fn replace(
    file: &Path,
    header: &Value,
    mut conversation: Conversation,
    write: impl FnOnce(&mut Conversation, &mut BufWriter<fs::File>) -> Result<(), RuntimeError>,
) -> Result<(), RuntimeError> {
    let staged = file.with_extension("jsonl.new");
    let mut out = BufWriter::new(fs::File::create(&staged).map_err(unavailable)?);
    out.write_all(conversation.title.as_deref().unwrap_or_default())
        .and_then(|()| writeln!(out, "{header}"))
        .map_err(unavailable)?;
    write(&mut conversation, &mut out)?;
    let out = out.into_inner().map_err(|e| unavailable(e.into_error()))?;
    out.sync_all().map_err(unavailable)?;
    drop(out);
    // Windows does not replace a file that is open.
    drop(conversation);
    #[cfg(all(test, target_os = "linux"))]
    assert!(!tests::open(file), "{} is open", file.display());
    fs::rename(&staged, file).map_err(unavailable)
}
/// Make every subagent of the conversation in `main` work in `workspace` too.
/// AiDEX keeps no digest of their files, so nothing else of them changes.
fn move_subagents(main: &Path, workspace: &str) -> Result<(), RuntimeError> {
    let subagents = files(main.parent().unwrap_or(main)).map_err(unavailable)?;
    let subagents = subagents
        .iter()
        .filter(|file| *file != main && file.extension().is_some_and(|ending| ending == "jsonl"));
    for file in subagents {
        fs::File::open(file).map_err(unavailable)?;
        // What has no header is no conversation, and OMP opens none from it.
        let Ok(conversation) = Conversation::read(file) else {
            continue;
        };
        let header = moved(&conversation.header, workspace);
        if header != conversation.header {
            replace(file, &header, conversation, |conversation, out| {
                let copied = io::copy(&mut conversation.entries, out);
                copied.map(|_| ()).map_err(unavailable)
            })?;
        }
    }
    Ok(())
}
/// The header with the workspace where it is now, and the other folders of
/// the conversation where they moved with it.
fn moved(header: &Value, workspace: &str) -> Value {
    let mut header = header.clone();
    let old = header["cwd"].as_str().unwrap_or_default().to_owned();
    header["cwd"] = json!(workspace);
    if let Some(folders) = header["additionalDirectories"].as_array() {
        let folders: Vec<_> = folders
            .iter()
            .filter_map(Value::as_str)
            .filter_map(|folder| {
                [rebase(folder, &old, workspace), folder.to_owned()]
                    .into_iter()
                    .find(|folder| Path::new(folder).is_dir())
            })
            .filter(|folder| folder != workspace)
            .collect();
        if folders.is_empty() {
            header
                .as_object_mut()
                .unwrap()
                .remove("additionalDirectories");
        } else {
            header["additionalDirectories"] = json!(folders);
        }
    }
    header
}
/// Whether `path` is written the way Windows does.
fn windows(path: &str) -> bool {
    path.starts_with(r"\\") || path.as_bytes().get(1) == Some(&b':')
}
/// The names in `path`. The first one is empty for a path from the root.
fn names(path: &str) -> Vec<&str> {
    let windows = windows(path);
    let path = path.trim_end_matches(|c| c == '/' || (windows && c == '\\'));
    path.split(|c| c == '/' || (windows && c == '\\')).collect()
}
/// Where `path` is after a move that took a folder from `old` to `new`. The
/// names `old` and `new` end with alike moved together, so everything beside
/// them did too; what was elsewhere stays.
fn rebase(path: &str, old: &str, new: &str) -> String {
    let (path_names, old_names, new_names) = (names(path), names(old), names(new));
    let alike = old_names
        .iter()
        .rev()
        .zip(new_names.iter().rev())
        .take_while(|(old, new)| old == new)
        .count();
    let same = alike == old_names.len() && alike == new_names.len();
    let base = &old_names[..old_names.len() - alike];
    match path_names.strip_prefix(base) {
        Some(rest) if !same => {
            let separator = if windows(new) { "\\" } else { "/" };
            let mut moved = new_names[..new_names.len() - alike].to_vec();
            moved.extend(rest);
            moved.join(separator)
        }
        _ => path.to_owned(),
    }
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
    fn lines_of(text: &[u8]) -> Vec<String> {
        let text = String::from_utf8_lossy(text);
        text.lines().map(str::to_owned).collect()
    }
    /// Whether this process has `file` open.
    #[cfg(target_os = "linux")]
    pub(super) fn open(file: &Path) -> bool {
        let file = file.canonicalize().unwrap();
        let handles = fs::read_dir("/proc/self/fd").unwrap().flatten();
        handles
            .filter_map(|handle| fs::read_link(handle.path()).ok())
            .any(|path| path == file)
    }
    #[test]
    fn a_moved_conversation_names_the_new_folder_and_keeps_its_digest() {
        let folder = tempfile::tempdir().unwrap();
        let file = conversation(folder.path(), &header("/old/work"), 3, "");
        let before = lines(&file);
        let saved = digest(&file).unwrap();
        assert_eq!(reopen(&file, &saved, false, "/new/work").unwrap(), "id-1");
        assert_eq!(digest(&file).unwrap(), saved);
        let after = lines(&file);
        assert_eq!(after[0], before[0]);
        assert_eq!(after[2..], before[2..]);
        let mut expected = header("/old/work");
        expected["cwd"] = json!("/new/work");
        assert_eq!(serde_json::from_str::<Value>(&after[1]).unwrap(), expected);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        // Nothing to change a second time.
        let modified = || fs::metadata(&file).unwrap().modified().unwrap();
        let written = modified();
        reopen(&file, &saved, false, "/new/work").unwrap();
        assert_eq!(modified(), written);
    }
    #[test]
    fn the_subagents_of_a_conversation_move_with_it() {
        let folder = tempfile::tempdir().unwrap();
        let main = conversation(folder.path(), &header("/old/work"), 1, "");
        let saved = digest(&main).unwrap();
        // One that started another, whose last line OMP did not finish.
        let first = folder.path().join("aidex");
        let second = first.join("Looker/Scout");
        for folder in [&first, &second] {
            fs::create_dir_all(folder).unwrap();
            let file = conversation(folder, &header("/old/work"), 2, r#"{"type":"mess"#);
            fs::rename(file, folder.join("Agent.jsonl")).unwrap();
        }
        let first = first.join("Agent.jsonl");
        let output = folder.path().join("aidex/rows.jsonl");
        let rows = "{\"cwd\":\"/old/work\"}\nnot a line of JSON";
        fs::write(&output, rows).unwrap();
        let before = fs::read_to_string(&first).unwrap();
        reopen(&main, &saved, false, "/new/work").unwrap();
        let expected = before.replace("/old/work", "/new/work");
        for file in [&first, &second.join("Agent.jsonl")] {
            let after = fs::read_to_string(file).unwrap();
            // The order of what is in the header does not matter.
            let (mut after, mut expected): (Vec<_>, Vec<_>) =
                (after.split('\n').collect(), expected.split('\n').collect());
            let parsed =
                |lines: &mut Vec<&str>| -> Value { serde_json::from_str(lines.remove(1)).unwrap() };
            assert_eq!(parsed(&mut after), parsed(&mut expected));
            assert_eq!(after, expected);
        }
        assert_eq!(fs::read_to_string(&output).unwrap(), rows);
        assert_eq!(files(folder.path()).unwrap().len(), 4);
        // Also when the conversation itself was moved before.
        fs::write(&first, before).unwrap();
        reopen(&main, &saved, false, "/new/work").unwrap();
        assert!(!fs::read_to_string(&first).unwrap().contains("/old/work"));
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
    fn a_copy_has_what_was_saved_and_an_id_of_its_own() {
        let folder = tempfile::tempdir().unwrap();
        let saved = digest(&conversation(folder.path(), &header("/w"), 2, "")).unwrap();
        let file = conversation(folder.path(), &header("/w"), 3, r#"{"type":"mess"#);
        let before = fs::read(&file).unwrap();
        let copy = folder.path().join("copy.jsonl");
        let id = fork(&file, &saved, &copy).unwrap();
        let written = lines(&copy);
        assert_eq!(written[0], lines_of(&before)[0]);
        assert_eq!(written[2..], ENTRIES[..2]);
        let mut head: Value = serde_json::from_str(&written[1]).unwrap();
        assert!(head.as_object_mut().unwrap().remove("timestamp").is_some());
        let mut expected = header("/w");
        expected["id"] = json!(id);
        expected["parentSession"] = json!("id-1");
        expected["providerPromptCacheKey"] = json!("id-1");
        assert_eq!(head, expected);
        assert_ne!(id, "id-1");
        // It is continued like any other, and the first one is as it was.
        let copied = digest(&copy).unwrap();
        assert_ne!(copied, saved);
        assert_eq!(reopen(&copy, &copied, false, "/w").unwrap(), id);
        assert_eq!(fs::read(&file).unwrap(), before);
        // A copy of a copy keeps the first one's cache.
        let third = folder.path().join("third.jsonl");
        fork(&copy, &copied, &third).unwrap();
        let head: Value = serde_json::from_str(&lines(&third)[1]).unwrap();
        assert_eq!(head["parentSession"], id);
        assert_eq!(head["providerPromptCacheKey"], "id-1");
        // One that never was at that point has nothing to copy.
        let refused = fork(&file, "other", &third).unwrap_err();
        assert_eq!(refused.code, "resume_unavailable");
    }
    #[test]
    fn a_conversation_that_is_not_the_saved_one_is_refused_and_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let mut other = header("/w");
        other["id"] = json!("id-2");
        let saved = digest(&conversation(folder.path(), &other, 2, "")).unwrap();
        let file = conversation(folder.path(), &header("/w"), 3, "");
        let before = lines(&file);
        let refused = |saved: &str| reopen(&file, saved, true, "/new").unwrap_err().code;
        assert_eq!(refused(&saved), "resume_unavailable");
        assert_eq!(refused(""), "resume_unavailable");
        assert_eq!(lines(&file), before);
        for broken in ["", "{", "{}\n", "{\"type\":\"session\",\"id\":\"\"}\n"] {
            fs::write(&file, broken).unwrap();
            assert_eq!(digest(&file).unwrap_err().code, "resume_unavailable");
        }
    }
    #[test]
    fn other_folders_of_a_conversation_move_with_the_drive() {
        for (path, old, new, expected) in [
            (
                "/m/a/AiDEX/lib",
                "/m/a/AiDEX/app",
                "/m/b/AiDEX/app",
                "/m/b/AiDEX/lib",
            ),
            ("/old/app/sub", "/old/app", "/new/place", "/new/place/sub"),
            ("/srv/shared", "/old/app", "/new/app", "/srv/shared"),
            ("/m/a/lib", "/m/a/app", "/m/a/app", "/m/a/lib"),
            (
                r"E:\AiDEX\lib",
                r"E:\AiDEX\app",
                "/m/AiDEX/app",
                "/m/AiDEX/lib",
            ),
            (
                r"E:\AiDEX\lib",
                r"E:\AiDEX\app",
                r"F:\AiDEX\app",
                r"F:\AiDEX\lib",
            ),
            (
                "/m/AiDEX/lib",
                "/m/AiDEX/app",
                r"F:\AiDEX\app",
                r"F:\AiDEX\lib",
            ),
        ] {
            assert_eq!(rebase(path, old, new), expected, "{path}");
        }
        let drive = tempfile::tempdir().unwrap();
        // With the separator of this system throughout.
        let place = |path: &str| {
            let path: std::path::PathBuf = path.split('/').collect();
            drive.path().join(path).to_string_lossy().into_owned()
        };
        for folder in ["b/app", "b/lib"] {
            fs::create_dir_all(place(folder)).unwrap();
        }
        let mut header = header(&place("a/app"));
        header["additionalDirectories"] = json!([place("a/lib"), place("a/gone")]);
        let moved = moved(&header, &place("b/app"));
        assert_eq!(moved["additionalDirectories"], json!([place("b/lib")]));
    }
}
