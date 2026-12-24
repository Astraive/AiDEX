//! OMP asks before it runs a tool by opening a dialog with the choices
//! "Approve" and "Deny". Its text is all the dialog has: the tool, sometimes
//! why it asks, and what the call would do. It does not name the call, so
//! AiDEX pairs it with the one call of that tool that has started and did not
//! ask yet. When there are several, or none, the person sees the dialog's own
//! text alone and AiDEX answers nothing by itself.
//!
//! In OMP's own mode for accepted edits a file outside the project is written
//! without a question. So AiDEX has OMP ask for every edit and answers those
//! that stay in the project itself.
use super::launch::argument;
use serde_json::{Value, json};
use std::path::{Component, Path};

const APPROVE: &str = "Approve";
const DENY: &str = "Deny";
/// Folders with files that decide what runs later, for Git, editors and coding
/// agents. A person decides about edits there.
const GUARDED: [&str; 16] = [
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
];

/// A tool call that has started.
#[derive(Clone, Debug)]
pub(crate) struct Call {
    pub id: String,
    tool: String,
    pub arguments: Value,
    asked: bool,
}
/// The calls of the running turn that have not ended.
#[derive(Debug, Default)]
pub(crate) struct Calls(Vec<Call>);
/// A request to run a tool.
#[derive(Debug)]
pub(crate) struct Ask {
    /// The dialog's id, which the answer names.
    id: Value,
    pub tool: String,
    /// What OMP shows the person, unchanged.
    pub text: String,
    /// The call it is about, when that is certain.
    pub call: Option<Call>,
}
impl Calls {
    pub fn observe(&mut self, frame: &Value) {
        let Some(id) = frame["toolCallId"].as_str() else {
            return;
        };
        match frame["type"].as_str() {
            Some("tool_execution_start") => {
                self.0.retain(|call| call.id != id);
                self.0.push(Call {
                    id: id.to_owned(),
                    tool: frame["toolName"].as_str().unwrap_or_default().to_owned(),
                    arguments: frame["args"].clone(),
                    asked: false,
                });
            }
            Some("tool_execution_end") => self.0.retain(|call| call.id != id),
            _ => {}
        }
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
    /// The request `frame` makes, if it is one.
    pub fn ask(&mut self, frame: &Value) -> Option<Ask> {
        let (tool, text) = asked(frame)?;
        let mut calls = self
            .0
            .iter_mut()
            .filter(|call| !call.asked && call.tool == tool);
        let call = match (calls.next(), calls.next()) {
            (Some(call), None) => {
                call.asked = true;
                Some(call.clone())
            }
            _ => None,
        };
        Some(Ask {
            id: frame["id"].clone(),
            tool: tool.to_owned(),
            text: text.to_owned(),
            call,
        })
    }
}
impl Ask {
    pub fn answer(&self, approved: bool) -> Value {
        let choice = if approved { APPROVE } else { DENY };
        json!({"type":"extension_ui_response","id":self.id,"value":choice})
    }
    /// What the person decides about: OMP's own words, and the call as the
    /// agent made it.
    pub fn arguments(&self) -> Value {
        let mut arguments = json!({"request": self.text});
        if let Some(call) = &self.call {
            arguments["tool_call_id"] = json!(call.id);
            arguments["arguments"] = call.arguments.clone();
        }
        arguments
    }
    /// Whether this is an edit of ordinary files of the project in `workspace`
    /// and of nothing else.
    pub fn edits_only(&self, workspace: &Path) -> bool {
        let Some(call) = &self.call else {
            return false;
        };
        let paths = match self.tool.as_str() {
            "write" => written(&self.text, &call.arguments),
            "edit" => edited(&self.text),
            _ => None,
        };
        paths.is_some_and(|paths| {
            !paths.is_empty() && paths.iter().all(|path| ordinary(path, workspace))
        })
    }
}
/// The tool and the text of a dialog that asks to run one.
fn asked(frame: &Value) -> Option<(&str, &str)> {
    if frame["type"] != "extension_ui_request"
        || frame["method"] != "select"
        || !frame["id"].is_string()
        || frame["options"] != json!([APPROVE, DENY])
    {
        return None;
    }
    let text = frame["title"].as_str()?;
    let tool = text.lines().next()?.strip_prefix("Allow tool: ")?.trim();
    (!tool.is_empty()).then_some((tool, text))
}
/// The file a `write` request names. The text is cut after the path, and a path
/// can have line breaks, so it has to be the one the call has.
fn written<'a>(text: &'a str, arguments: &Value) -> Option<Vec<&'a str>> {
    let mut lines = text.split('\n').skip(1);
    let path = lines.next()?.strip_prefix("Path: ")?;
    (lines.next() == Some("Content:") && arguments["path"] == path).then(|| vec![path])
}
/// The files an `edit` request names, one on a line, and where it moves them.
fn edited(text: &str) -> Option<Vec<&str>> {
    let mut paths = vec![];
    for line in text.split('\n').skip(1) {
        if let Some(path) = line.strip_prefix("File: ") {
            paths.push(path);
        } else {
            let mut ends = line.strip_prefix("Move: ")?.split(" → ");
            match (ends.next(), ends.next(), ends.next()) {
                (Some(from), Some(to), None) => paths.extend([from, to]),
                _ => return None,
            }
        }
    }
    Some(paths)
}
/// Whether `path` is certainly a file in `workspace`. OMP reads some paths in
/// a way of its own: a home folder, a drive, an address, a part of an archive.
/// AiDEX does not follow that, so a path that could be one is not ordinary.
fn ordinary(path: &str, workspace: &Path) -> bool {
    let drive = path.as_bytes();
    let rest = match drive {
        [letter, b':', b'\\' | b'/', ..] if cfg!(windows) && letter.is_ascii_alphabetic() => {
            &path[2..]
        }
        _ => path,
    };
    let unusual = |c: char| {
        matches!(c, ':' | '…' | '*' | '?' | '"' | '<' | '>' | '|')
            || c.is_control()
            || (c.is_whitespace() && c != ' ')
            // Windows also knows a long name by a short one with a `~` in it.
            || c == if cfg!(windows) { '~' } else { '\\' }
    };
    if rest.is_empty()
        || rest == "(unknown)"
        || rest != rest.trim()
        || rest.starts_with(['~', '@', '['])
        || rest.contains(unusual)
    {
        return false;
    }
    let Ok(root) = workspace.canonicalize() else {
        return false;
    };
    let path = Path::new(path);
    let inside = if path.is_absolute() {
        let plain = argument(&root);
        let folders = [root.as_path(), workspace, Path::new(&plain)];
        match folders.iter().find_map(|f| path.strip_prefix(f).ok()) {
            Some(inside) => inside,
            None => return false,
        }
    } else {
        path
    };
    let mut place = root.clone();
    let mut names = inside.components().peekable();
    if names.peek().is_none() {
        return false;
    }
    while let Some(name) = names.next() {
        let Component::Normal(name) = name else {
            return false;
        };
        let text = name.to_string_lossy();
        // Windows ignores dots and spaces at the end of a name.
        if text.ends_with(['.', ' ']) || GUARDED.iter().any(|g| text.eq_ignore_ascii_case(g)) {
            return false;
        }
        place.push(name);
        let last = names.peek().is_none();
        match std::fs::symlink_metadata(&place) {
            // A link leads somewhere else, also one whose target is missing.
            Ok(found) if crate::state::unsafe_link(&found) => return false,
            Ok(found)
                if if last {
                    found.is_file()
                } else {
                    found.is_dir()
                } => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    fn start(id: &str, tool: &str, arguments: &Value) -> Value {
        json!({"type":"tool_execution_start","toolCallId":id,"toolName":tool,"args":arguments})
    }
    fn dialog(text: &str) -> Value {
        json!({"type":"extension_ui_request","id":"ui-1","method":"select","title":text,"options":["Approve","Deny"]})
    }
    fn write(path: &str) -> Ask {
        let mut calls = Calls::default();
        calls.observe(&start("w", "write", &json!({"path":path,"content":"x"})));
        let text = format!("Allow tool: write\nPath: {path}\nContent:\nx");
        calls.ask(&dialog(&text)).unwrap()
    }
    #[test]
    fn a_request_is_paired_only_with_the_one_call_it_can_be_about() {
        let mut calls = Calls::default();
        let text = "Allow tool: bash\nCommand: make";
        // Nothing started: a helper inside a code cell can ask too.
        assert!(calls.ask(&dialog(text)).unwrap().call.is_none());
        calls.observe(&start("a", "bash", &json!({"command":"make"})));
        calls.observe(&start("other", "eval", &json!({})));
        let ask = calls.ask(&dialog(text)).unwrap();
        assert_eq!(ask.call.as_ref().unwrap().id, "a");
        assert_eq!(
            ask.arguments(),
            json!({"request":text,"tool_call_id":"a","arguments":{"command":"make"}})
        );
        // The same call does not ask twice, so this one is about something else.
        let ask = calls.ask(&dialog(text)).unwrap();
        assert!(ask.call.is_none());
        assert_eq!(ask.arguments(), json!({"request":text}));
        calls.observe(&start("b", "bash", &json!({"command":"one"})));
        calls.observe(&start("c", "bash", &json!({"command":"two"})));
        assert!(calls.ask(&dialog(text)).unwrap().call.is_none());
        calls.observe(&json!({"type":"tool_execution_end","toolCallId":"b","toolName":"bash"}));
        assert_eq!(calls.ask(&dialog(text)).unwrap().call.unwrap().id, "c");
    }
    #[test]
    fn only_a_dialog_that_asks_to_run_a_tool_is_a_request() {
        let mut calls = Calls::default();
        for frame in [
            json!({"type":"extension_ui_request","id":"1","method":"select","title":"Pick one","options":["Approve","Deny"]}),
            json!({"type":"extension_ui_request","id":"1","method":"select","title":"Allow tool: bash","options":["Yes","No"]}),
            json!({"type":"extension_ui_request","id":"1","method":"confirm","title":"Allow tool: bash","options":["Approve","Deny"]}),
            json!({"type":"extension_ui_request","id":1,"method":"select","title":"Allow tool: bash","options":["Approve","Deny"]}),
            dialog("Allow tool: "),
        ] {
            assert!(calls.ask(&frame).is_none(), "{frame}");
        }
        let ask = calls.ask(&dialog("Allow tool: bash")).unwrap();
        for (approved, value) in [(true, "Approve"), (false, "Deny")] {
            assert_eq!(
                ask.answer(approved),
                json!({"type":"extension_ui_response","id":"ui-1","value":value})
            );
        }
    }
    #[test]
    fn an_edit_of_ordinary_project_files_is_recognised() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "").unwrap();
        let absolute = root.join("src/new.rs");
        let absolute = absolute.to_str().unwrap();
        for path in ["src/a.rs", "new folder/b.txt", "app/[id]/$x.ts", absolute] {
            assert!(write(path).edits_only(root), "{path}");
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
            "[src/a.rs#1A2B]",
            ".git/config",
            "sub/.GIT/hooks/pre-commit",
            ".omp/config.yml",
            "src/a.rs\nContent:\n/../../outside.txt",
            "a\u{a0}b",
            "long[…12ch elided…]",
            "src/a.rs/b",
        ] {
            assert!(!write(path).edits_only(root), "{path}");
        }
        assert!(!write("a.txt").edits_only(&root.join("missing")));
    }
    #[test]
    fn an_edit_counts_only_when_every_file_it_names_does() {
        let project = tempfile::tempdir().unwrap();
        let edit = |details: &str| {
            let mut calls = Calls::default();
            calls.observe(&start("e", "edit", &json!({"input":"patch"})));
            let text = format!("Allow tool: edit\n{details}");
            calls
                .ask(&dialog(&text))
                .unwrap()
                .edits_only(project.path())
        };
        assert!(edit("File: a.txt\nFile: b/c.txt"));
        assert!(edit("File: a.txt\nMove: a.txt → b.txt"));
        for details in [
            "File: (unknown)",
            "File: a.txt\nother",
            "File: a.txt\nFile: ../b.txt",
            "File: a.txt\nMove: a.txt → ../b.txt",
            "Move: a.txt → b.txt → c.txt",
            "Reason: a protected file\nFile: a.txt",
            "",
        ] {
            assert!(!edit(details), "{details}");
        }
        // Without its call nothing is certain.
        let text = "Allow tool: edit\nFile: a.txt";
        let ask = Calls::default().ask(&dialog(text)).unwrap();
        assert!(!ask.edits_only(project.path()));
    }
    #[cfg(unix)]
    #[test]
    fn a_link_leads_out_of_the_project() {
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("a.txt"), "").unwrap();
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
            assert!(!write(path).edits_only(root), "{path}");
        }
    }
}
