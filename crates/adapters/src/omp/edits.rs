//! Which calls of OMP's `write` and `edit` only edit ordinary files of the
//! project. Where edits are accepted, AiDEX answers for those itself, and a
//! person decides about every other one: a file elsewhere, one that decides
//! what runs later, a deletion, a move onto another file, and everything
//! AiDEX cannot read for certain.
//!
//! What a call does is read from its arguments. OMP's dialog leaves out some
//! of it and has a path as it is, so its text only confirms that OMP reads
//! the call in the same way. An `edit` has another form for each edit mode of
//! OMP 18.8.7; the arguments do not name the mode, so no form may mean
//! anything else in another one.
use super::launch::argument;
use serde_json::{Map, Value};
use std::{
    collections::HashSet,
    path::{Component, Path},
};

/// Names of folders and files that decide what runs later, for Git, editors,
/// coding agents and Bun.
const GUARDED: [&str; 17] = [
    ".git",
    ".github",
    ".husky",
    ".aidex",
    ".agents",
    ".omp",
    ".pi",
    ".claude",
    ".codex",
    ".gemini",
    ".opencode",
    ".cursor",
    ".vscode",
    ".idea",
    ".devcontainer",
    ".windsurf",
    "bunfig.toml",
];

/// Whether a disk may take `name` for one of [`GUARDED`]. Disks compare letters
/// without their case, also some outside ASCII with one in it, and some leave
/// out characters nobody sees. So everything else outside ASCII is left out
/// here: a person is asked once more for a name such as `é.git`.
fn guarded(name: &str) -> bool {
    let folded = name.chars().flat_map(|c| {
        let upper = c.to_uppercase();
        upper.flat_map(char::to_lowercase)
    });
    let folded: String = folded.filter(char::is_ascii).collect();
    // Windows ignores dots and spaces at the end of a name.
    GUARDED.contains(&folded.trim_end_matches(['.', ' ']))
}

/// Whether the call of `tool` with `arguments`, which OMP asks about with
/// `text`, only edits ordinary files of the project in `workspace`.
pub(super) fn ordinary(tool: &str, text: &str, arguments: &Value, workspace: &Path) -> bool {
    let edit = match tool {
        "write" => written(text, arguments),
        "edit" => Edit::of(arguments).filter(|edit| edit.request() == text),
        _ => None,
    };
    edit.is_some_and(|edit| edit.is_ordinary(workspace))
}

/// What a call does to files. It deletes none.
#[derive(Debug, Default, PartialEq, Eq)]
struct Edit {
    files: Vec<File>,
    /// From where to where, for a file that is in `files` too.
    moves: Vec<(String, String)>,
}
#[derive(Debug, PartialEq, Eq)]
struct File {
    path: String,
    /// The call changes what is there and does not make the file.
    exists: bool,
}
/// The file a `write` makes or gives new content. OMP can cut the content it
/// shows, so the text is compared up to there.
fn written(text: &str, arguments: &Value) -> Option<Edit> {
    let path = arguments["path"].as_str()?;
    let shown = format!("Allow tool: write\nPath: {path}\nContent:\n");
    let mut edit = Edit::default();
    edit.file(path, false);
    text.starts_with(&shown).then_some(edit)
}
impl Edit {
    fn file(&mut self, path: &str, exists: bool) {
        self.files.push(File {
            path: path.to_owned(),
            exists,
        });
    }
    /// Move the file named last.
    fn rename(&mut self, to: &str) -> Option<()> {
        let from = self.files.last()?.path.clone();
        self.moves.push((from, to.to_owned()));
        Some(())
    }
    /// What the call of `edit` with `arguments` does. `None` when it deletes a
    /// file or is not in a form AiDEX knows.
    fn of(arguments: &Value) -> Option<Self> {
        let fields = arguments.as_object()?;
        if let Some(input) = fields.get("input") {
            only(fields, &["input"])?;
            let input = input.as_str()?;
            return Self::sections(input).or_else(|| Self::patch(input));
        }
        let mut edit = Self::default();
        let path = fields.get("path")?.as_str()?;
        let Some(entries) = fields.get("edits") else {
            // Edit mode `replace`.
            only(fields, &["path", "old_string", "new_string", "replace_all"])?;
            (fields.get("old_string")?.is_string() && fields.get("new_string")?.is_string())
                .then_some(())?;
            edit.file(path, true);
            return Some(edit);
        };
        // Edit mode `patch`: every entry is about the same file.
        only(fields, &["path", "edits"])?;
        let entries = entries.as_array()?;
        let given = |entry: &Value, name: &str| match &entry[name] {
            Value::Null => Some(None),
            value => value.as_str().map(|text| Some(text.to_owned())),
        };
        let mut changes = false;
        for entry in entries {
            only(entry.as_object()?, &["op", "rename", "diff"])?;
            given(entry, "diff")?;
            let rename = given(entry, "rename")?;
            match given(entry, "op")?.as_deref() {
                None | Some("update") => changes = true,
                Some("create") => {}
                _ => return None,
            }
            edit.moves
                .extend(rename.map(|to| (path.to_owned(), to.clone())));
        }
        edit.file(path, changes);
        (!entries.is_empty()).then_some(edit)
    }
    /// Edit mode `hashline`: `[PATH#TAG]` begins the part of a file that is
    /// there, `PUT` and `CUT` change its lines, `MV` moves it, and `REM`
    /// deletes it.
    fn sections(input: &str) -> Option<Self> {
        let mut edit = Self::default();
        for line in input.split('\n') {
            if let Some(header) = line.strip_prefix('[') {
                let (path, tag) = header.strip_suffix(']')?.rsplit_once('#')?;
                let tagged = tag.len() == 4 && tag.bytes().all(|c| c.is_ascii_hexdigit());
                tagged.then_some(())?;
                edit.file(path, true);
            } else if let Some(to) = line.strip_prefix("MV ") {
                let quoted = |mark| to.strip_prefix(mark)?.strip_suffix(mark);
                edit.rename(quoted('"').or_else(|| quoted('\'')).unwrap_or(to))?;
            } else if !(matches!(line, "" | "*** Begin Patch" | "*** End Patch")
                || ["+", "PUT ", "CUT "].iter().any(|op| line.starts_with(op)))
            {
                return None;
            }
        }
        (!edit.files.is_empty()).then_some(edit)
    }
    /// Edit mode `apply_patch`: `*** Update File: PATH` and the like begin the
    /// part of a file, and lines with a mark before them say what changes.
    fn patch(input: &str) -> Option<Self> {
        let mut edit = Self::default();
        for line in input.split('\n') {
            if let Some(path) = line.strip_prefix("*** Add File: ") {
                edit.file(path, false);
            } else if let Some(path) = line.strip_prefix("*** Update File: ") {
                edit.file(path, true);
            } else if let Some(to) = line.strip_prefix("*** Move to: ") {
                edit.rename(to)?;
            } else if !matches!(line, "" | "*** Begin Patch" | "*** End Patch") {
                // OMP ignores the space before the line that begins a part.
                let begins = line.trim_start().starts_with("***") && line != "*** End of File";
                let marked = line.starts_with(['+', '-', ' ', '@']) || line == "*** End of File";
                (marked && !begins && !edit.files.is_empty()).then_some(())?;
            }
        }
        (!edit.files.is_empty()).then_some(edit)
    }
    /// The text OMP asks with.
    fn request(&self) -> String {
        let files = self.files.iter().map(|file| format!("File: {}", file.path));
        let moves = self.moves.iter().map(|(a, b)| format!("Move: {a} → {b}"));
        let lines = std::iter::once("Allow tool: edit".to_owned()).chain(files);
        lines.chain(moves).collect::<Vec<_>>().join("\n")
    }
    fn is_ordinary(&self, workspace: &Path) -> bool {
        let mut new = HashSet::new();
        for file in &self.files {
            match exists(&file.path, workspace) {
                Some(true) => {}
                // OMP looks for a missing file in other folders.
                Some(false) if !file.exists => {
                    new.insert(&file.path);
                }
                _ => return false,
            }
        }
        // Nothing may be where a file goes, and nothing else may go there in
        // the same call. Names can differ and mean the same file, so then it
        // has to be the only new one.
        let mut moves = self.moves.iter();
        moves.all(|(_, to)| exists(to, workspace) == Some(false) && new.insert(to))
            && (self.moves.is_empty() || new.len() == 1)
    }
}
/// Refuses `fields` with any other name than `names`.
fn only(fields: &Map<String, Value>, names: &[&str]) -> Option<()> {
    let known = |name: &String| names.contains(&name.as_str());
    fields.keys().all(known).then_some(())
}
/// Whether the ordinary file `path` of `workspace` is there. `None` for a path
/// that is not certainly one: OMP reads some in a way of its own (a home
/// folder, a drive, an address, a part of an archive, a name in quotes), which
/// AiDEX does not follow.
fn exists(path: &str, workspace: &Path) -> Option<bool> {
    let rest = match path.as_bytes() {
        [letter, b':', b'\\' | b'/', ..] if cfg!(windows) && letter.is_ascii_alphabetic() => {
            &path[2..]
        }
        _ => path,
    };
    let unusual = |c: char| {
        matches!(c, ':' | '…' | '*' | '?' | '"' | '<' | '>' | '|')
            || c.is_control()
            || (c.is_whitespace() && c != ' ')
            || (c == '\\' && !cfg!(windows))
    };
    if rest.is_empty()
        || rest == "(unknown)"
        || rest != rest.trim()
        || rest.starts_with(['~', '@', '[', '\''])
        || rest.contains(unusual)
    {
        return None;
    }
    let root = workspace.canonicalize().ok()?;
    let path = Path::new(path);
    let inside = if path.is_absolute() {
        let plain = argument(&root);
        let folders = [root.as_path(), workspace, Path::new(&plain)];
        folders.iter().find_map(|f| path.strip_prefix(f).ok())?
    } else {
        path
    };
    let mut place = root.clone();
    let mut found = None;
    let mut names = inside.components().peekable();
    while let Some(name) = names.next() {
        let Component::Normal(name) = name else {
            return None;
        };
        let text = name.to_string_lossy();
        // Windows ignores dots and spaces at the end of a name, and knows a
        // long name by a short one with a `~` in it too. The name of the
        // workspace itself can have one.
        if text.contains('~') || text.ends_with(['.', ' ']) || guarded(&text) {
            return None;
        }
        place.push(name);
        found = Some(match std::fs::symlink_metadata(&place) {
            // A link leads somewhere else, also one whose target is missing.
            Ok(file) if crate::state::unsafe_link(&file) => return None,
            Ok(file) if names.peek().is_none() => file.is_file().then_some(true)?,
            Ok(folder) => folder.is_dir().then_some(true)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => return None,
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    /// A project with `a.txt`, `b.txt` and `src/c.rs`.
    fn project() -> tempfile::TempDir {
        let project = tempfile::tempdir().unwrap();
        fill(project.path());
        project
    }
    fn fill(root: &Path) {
        fs::create_dir_all(root.join("src")).unwrap();
        for name in ["a.txt", "b.txt", "src/c.rs"] {
            fs::write(root.join(name), "text\n").unwrap();
        }
    }
    fn write(path: &str, root: &Path) -> bool {
        let text = format!("Allow tool: write\nPath: {path}\nContent:\nx");
        ordinary("write", &text, &json!({"path":path,"content":"x"}), root)
    }
    /// Whether AiDEX answers for `arguments`, asked about with these lines.
    fn edit(arguments: &Value, details: &str, root: &Path) -> bool {
        let text = format!("Allow tool: edit\n{details}");
        ordinary("edit", &text, arguments, root)
    }
    fn replace(path: &str) -> Value {
        json!({"path":path,"old_string":"text","new_string":"new"})
    }
    fn input(input: &str) -> Value {
        json!({"input":input})
    }
    #[test]
    fn a_file_is_ordinary_only_in_the_project() {
        let project = project();
        let root = project.path();
        let absolute = root.join("src/new.rs");
        for path in [
            "a.txt",
            "new folder/b.txt",
            "app/[id]/$x.ts",
            "Don't.md",
            "größe/übersicht.md",
            "設定/日本.git.md",
            absolute.to_str().unwrap(),
        ] {
            assert!(write(path, root), "{path}");
        }
        for path in [
            "",
            ".",
            "src",
            "../outside.txt",
            "src/../../outside.txt",
            "/etc/hosts",
            "~/notes.txt",
            "~other/notes.txt",
            "@/etc/hosts",
            ":/etc/hosts",
            "file:///etc/hosts",
            "xd://device",
            "archive.zip:inner.txt",
            "[src/c.rs#1A2B]",
            "'a.txt'",
            ".git/config",
            "sub/.GIT/hooks/pre-commit",
            ".omp/config.yml",
            "bunfig.toml",
            "packages/one/Bunfig.toml",
            ".v\u{17f}code/tasks.json",
            ".hu\u{17f}\u{212a}y/pre-commit",
            ".vs\u{200c}code/tasks.json",
            "\u{feff}.git/config",
            ".git\u{200d}/config",
            ".git.\u{200d}/config",
            "sub/.G\u{131}thub/workflows/a.yml",
            "bun\u{fb01}g.toml",
            "LONGNA~1.TXT",
            "a.txt\nContent:\n/../../outside.txt",
            "a\u{a0}b",
            "new\nname.txt",
            "bell\u{7}.txt",
            "long[…12ch elided…]",
            "a.txt/b",
        ] {
            assert!(!write(path, root), "{path}");
        }
        assert!(!write("a.txt", &root.join("missing")));
        // The path OMP shows is that of the call.
        let text = "Allow tool: write\nPath: a.txt\nContent:\nx";
        for arguments in [json!({"path":"../a.txt"}), json!({"path":7}), json!({})] {
            assert!(!ordinary("write", text, &arguments, root), "{arguments}");
        }
        let text = "Allow tool: write\nReason: a protected file\nPath: a.txt\nContent:\nx";
        assert!(!ordinary("write", text, &json!({"path":"a.txt"}), root));
        assert!(!ordinary("bash", "Allow tool: bash", &json!({}), root));
    }
    /// Windows shortens the names of folders above the project, like that of
    /// the user.
    #[test]
    fn the_folder_of_the_project_can_have_any_name() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("RUNNER~1").join("project");
        fill(&root);
        for name in ["a.txt", "src/new.rs"] {
            let path = root.join(name);
            assert!(write(path.to_str().unwrap(), &root), "{name}");
        }
        let short = root.join("PROGRA~1.TXT");
        assert!(!write(short.to_str().unwrap(), &root));
    }
    #[test]
    fn an_edit_is_ordinary_in_every_mode_of_omp() {
        let project = project();
        for (arguments, details) in [
            (replace("a.txt"), "File: a.txt"),
            (
                json!({"path":"a.txt","old_string":"text","new_string":"","replace_all":true}),
                "File: a.txt",
            ),
            (
                json!({"path":"a.txt","edits":[{"op":"update","diff":"@@\n-text\n+new"},{"diff":"@@"}]}),
                "File: a.txt",
            ),
            (
                json!({"path":"new.txt","edits":[{"op":"create","diff":"x"}]}),
                "File: new.txt",
            ),
            (
                json!({"path":"a.txt","edits":[{"op":null,"rename":"src/d.txt","diff":""}]}),
                "File: a.txt\nMove: a.txt → src/d.txt",
            ),
            (
                input(
                    "[a.txt#1A2B]\nPUT 1.=1:\n+REM\n+\n\n[src/c.rs#3c4d]\nCUT 1.=1 @x\nPUT >$ @x\n",
                ),
                "File: a.txt\nFile: src/c.rs",
            ),
            (
                input(
                    "*** Begin Patch\n[a.txt#1A2B]\nCUT 1.=1\nMV \"new name.txt\"\n*** End Patch\n",
                ),
                "File: a.txt\nMove: a.txt → new name.txt",
            ),
            (
                input("[a.txt#1A2B]\nMV 'd.txt'"),
                "File: a.txt\nMove: a.txt → d.txt",
            ),
            (
                input(
                    "*** Begin Patch\n*** Add File: new.txt\n+*** Delete File: a.txt\n\
                     *** Update File: a.txt\n@@ part\n same\n-text\n+new\n*** End of File\n*** End Patch\n",
                ),
                "File: new.txt\nFile: a.txt",
            ),
            (
                input(
                    "*** Update File: a.txt\n*** Move to: d.txt\n@@\n-text\n+new\n*** Update File: b.txt\n@@\n-text\n",
                ),
                "File: a.txt\nFile: b.txt\nMove: a.txt → d.txt",
            ),
        ] {
            assert!(edit(&arguments, details, project.path()), "{arguments}");
            // OMP says something else about it.
            for other in ["", "File: (unknown)", "File: other.txt"] {
                assert!(!edit(&arguments, other, project.path()), "{arguments}");
            }
            let more = format!("{details}\nFile: b.txt");
            assert!(!edit(&arguments, &more, project.path()), "{arguments}");
            let reason = format!("Reason: a protected file\n{details}");
            assert!(!edit(&arguments, &reason, project.path()), "{arguments}");
        }
    }
    #[test]
    fn a_person_decides_about_a_deletion() {
        let project = project();
        for arguments in [
            json!({"path":"a.txt","edits":[{"op":"delete"}]}),
            json!({"path":"a.txt","edits":[{"op":"update","diff":""},{"op":"delete"}]}),
            input("[a.txt#1A2B]\nREM\n"),
            input("[a.txt#1A2B]\nREM"),
            input("[a.txt#1A2B]\n  REM  \n"),
            input("[a.txt#1A2B]\r\nREM\r\n"),
            input("[a.txt#1A2B]\nPUT 1.=1:\n+x\nREM\n"),
            input("*** Begin Patch\n*** Delete File: a.txt\n*** End Patch\n"),
            input("*** Update File: a.txt\n@@\n-text\n*** Delete File: a.txt\n"),
            input("*** Update File: a.txt\n@@\n-text\n  *** Delete File: a.txt\n"),
            // In another mode this is the part of a file, which is deleted.
            input(" [a.txt#1A2B]\n REM\n*** End Patch\n*** Update File: a.txt\n@@\n-text\n"),
        ] {
            for details in ["File: a.txt", "File: a.txt\nFile: a.txt"] {
                assert!(
                    !edit(&arguments, details, project.path()),
                    "{arguments}: {details}"
                );
            }
        }
    }
    #[test]
    fn a_file_is_moved_only_to_a_free_place() {
        let project = project();
        fs::write(project.path().join(".git"), "").unwrap();
        for to in [
            "b.txt",
            "src",
            "a.txt",
            "../d.txt",
            ".git",
            ".vscode/tasks.json",
            "bunfig.toml",
        ] {
            let details = format!("File: a.txt\nMove: a.txt → {to}");
            for arguments in [
                json!({"path":"a.txt","edits":[{"rename":to,"diff":"@@"}]}),
                input(&format!("[a.txt#1A2B]\nMV {to}")),
                input(&format!(
                    "*** Update File: a.txt\n*** Move to: {to}\n@@\n-text\n"
                )),
            ] {
                assert!(!edit(&arguments, &details, project.path()), "{arguments}");
            }
        }
        // Another file goes there too, perhaps under another name.
        for (arguments, details) in [
            (
                input("[a.txt#1A2B]\nMV d.txt\n[b.txt#1A2B]\nMV D.txt"),
                "File: a.txt\nFile: b.txt\nMove: a.txt → d.txt\nMove: b.txt → D.txt",
            ),
            (
                input(
                    "*** Add File: d.txt\n+x\n*** Update File: a.txt\n*** Move to: d.txt\n@@\n-text",
                ),
                "File: d.txt\nFile: a.txt\nMove: a.txt → d.txt",
            ),
        ] {
            assert!(!edit(&arguments, details, project.path()), "{arguments}");
        }
        // OMP does not show where a new file goes.
        let made = json!({"path":"n.txt","edits":[{"op":"create","rename":"../n.txt","diff":"x"}]});
        assert!(!edit(&made, "File: n.txt", project.path()));
        assert!(!edit(
            &made,
            "File: n.txt\nMove: n.txt → ../n.txt",
            project.path()
        ));
    }
    /// OMP takes a file of the same name in another folder instead.
    #[test]
    fn a_file_has_to_be_there_to_be_changed() {
        let project = project();
        fs::create_dir(project.path().join(".vscode")).unwrap();
        fs::write(project.path().join(".vscode/settings.json"), "text\n").unwrap();
        for path in ["settings.json", "c.rs", "src"] {
            for arguments in [
                replace(path),
                json!({"path":path,"edits":[{"diff":"@@\n-text\n+new"}]}),
                json!({"path":path,"edits":[{"diff":"@@\n-text\n+new"},{"op":"create","diff":"x"}]}),
                input(&format!("[{path}#1A2B]\nCUT 1.=1")),
                input(&format!("*** Update File: {path}\n@@\n-text\n+new")),
            ] {
                let details = format!("File: {path}");
                assert!(!edit(&arguments, &details, project.path()), "{arguments}");
            }
        }
    }
    #[test]
    fn a_person_decides_about_a_call_in_another_form() {
        let project = project();
        for arguments in [
            Value::Null,
            json!({}),
            json!("a.txt"),
            json!({"path":"a.txt"}),
            json!({"path":"a.txt","old_string":"text"}),
            json!({"path":"a.txt","old_string":"text","new_string":7}),
            json!({"path":"a.txt","old_string":"text","new_string":"new","file":"b.txt"}),
            json!({"path":"a.txt","edits":[]}),
            json!({"path":"a.txt","edits":"[]"}),
            json!({"path":"a.txt","edits":[[]]}),
            json!({"path":"a.txt","edits":[{"op":"replace"}]}),
            json!({"path":"a.txt","edits":[{"op":7}]}),
            json!({"path":"a.txt","edits":[{"diff":"@@","path":"b.txt"}]}),
            json!({"path":"a.txt","edits":[{"old_string":"text","new_string":"new"}]}),
            json!({"path":"a.txt","input":"[a.txt#1A2B]\nCUT 1.=1"}),
            json!({"_input":"[a.txt#1A2B]\nCUT 1.=1"}),
            json!({"input":["[a.txt#1A2B]\nCUT 1.=1"]}),
            input(""),
            input("a.txt"),
            input("[a.txt]\nCUT 1.=1"),
            input("[a.txt#12]\nCUT 1.=1"),
            input("[a.txt#1A2B]\nPUT 1.=1:\nx"),
            input("*** Edit File: a.txt\n*** Find\ntext\n*** Replace\nnew"),
            input("MV d.txt\n[a.txt#1A2B]"),
        ] {
            assert!(
                !edit(&arguments, "File: a.txt", project.path()),
                "{arguments}"
            );
        }
    }
    /// A folder can have the name of a line OMP shows, and lead anywhere.
    #[cfg(unix)]
    #[test]
    fn a_path_is_not_read_from_what_omp_shows() {
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("a.txt"), "text\n").unwrap();
        let project = project();
        let root = project.path();
        for name in ["a.txt\nFile: x", "a.txt\nMove: a.txt → x"] {
            std::os::unix::fs::symlink(outside.path(), root.join(name)).unwrap();
            let path = format!("{name}/a.txt");
            let details = format!("File: {path}");
            assert!(!edit(&replace(&path), &details, root), "{path}");
            let to = format!("{name}/new.txt");
            let moved = json!({"path":"a.txt","edits":[{"rename":to,"diff":"@@"}]});
            let details = format!("File: a.txt\nMove: a.txt → {to}");
            assert!(!edit(&moved, &details, root), "{to}");
        }
        // In quotes it is another file for OMP than the one with that name.
        fs::create_dir_all(root.join("'..")).unwrap();
        fs::write(root.join("'../a.txt'"), "text\n").unwrap();
        let quoted = input("['../a.txt'#1A2B]\nCUT 1.=1");
        assert!(!edit(&quoted, "File: '../a.txt'", root));
    }
    #[cfg(unix)]
    #[test]
    fn a_link_leads_out_of_the_project() {
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("a.txt"), "").unwrap();
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        for (link, target) in [
            ("folder", outside.path().to_owned()),
            ("file.txt", outside.path().join("a.txt")),
            ("gone.txt", outside.path().join("missing.txt")),
        ] {
            std::os::unix::fs::symlink(target, root.join(link)).unwrap();
        }
        for path in ["folder/a.txt", "folder/new.txt", "file.txt", "gone.txt"] {
            assert!(!write(path, root), "{path}");
            assert!(
                !edit(&replace(path), &format!("File: {path}"), root),
                "{path}"
            );
        }
    }
}
