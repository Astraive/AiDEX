//! Source control tools against repositories initialised in-test (skipped without `git`).

#[path = "../common/mod.rs"]
mod common;

mod branches;
mod commit;
mod diff;
mod hostile;
mod remotes;
mod stage;

use std::path::Path;

use aidex_tools::{ToolError, scm};
use common::{Fixture, git, git_available, init_repo};
use serde_json::{Value, json};

/// A temporary repository and the source control tools.
struct Repo(Fixture);

impl Repo {
    fn new(files: &[(&str, &str)]) -> Option<Self> {
        let repo = Self::empty()?;
        init_repo(repo.path(), files);
        Some(repo)
    }

    /// A folder that is no repository yet.
    fn empty() -> Option<Self> {
        if !git_available() {
            return None;
        }
        let mut fixture = Fixture::new();
        fixture.registry = scm::read_tools().unwrap();
        scm::register_changes(&mut fixture.registry).unwrap();
        Some(Self(fixture))
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn write(&self, path: &str, content: impl AsRef<[u8]>) {
        self.0.write(path, content);
    }

    fn git(&self, args: &[&str]) -> String {
        git(self.path(), args)
    }

    fn call(&self, tool: &str, input: Value) -> Result<Value, ToolError> {
        self.0.run(tool, input).map(|output| output.content)
    }

    fn ok(&self, tool: &str, input: Value) -> Value {
        match self.call(tool, input.clone()) {
            Ok(value) => value,
            Err(error) => panic!("{tool} {input}: {error}"),
        }
    }

    /// The reason `tool` gives for refusing `input`.
    fn refused(&self, tool: &str, input: Value) -> &'static str {
        match self.call(tool, input.clone()) {
            Ok(value) => panic!("{tool} {input} was not refused: {value}"),
            Err(error) => error.reason(),
        }
    }

    fn status(&self) -> Value {
        self.ok("scm.status", json!({}))
    }

    fn state(&self) -> Value {
        self.status()["state"].clone()
    }

    /// `input` for the state the repository is in now.
    fn now(&self, mut input: Value) -> Value {
        input["expected"] = self.state();
        input
    }

    /// Everything a refused call must leave as it was.
    fn fingerprint(&self) -> String {
        [
            self.git(&[
                "status",
                "--porcelain=v2",
                "--branch",
                "--untracked-files=all",
            ]),
            self.git(&["diff"]),
            self.git(&["diff", "--cached"]),
            self.git(&["for-each-ref"]),
        ]
        .concat()
    }

    /// The content of `path` as it is staged.
    fn staged(&self, path: &str) -> String {
        self.git(&["show", &format!(":{path}")])
    }

    fn file(&self, target: Value, path: &str) -> Value {
        self.ok("scm.diff_file", json!({ "target": target, "path": path }))
    }
}

fn names(list: &Value) -> Vec<&str> {
    let entries = list.as_array().unwrap();
    entries
        .iter()
        .map(|entry| entry["path"].as_str().unwrap())
        .collect()
}

fn find<'a>(list: &'a Value, path: &str) -> &'a Value {
    let entries = list.as_array().unwrap();
    entries
        .iter()
        .find(|entry| entry["path"] == path)
        .unwrap_or_else(|| panic!("{path} is missing from {entries:?}"))
}

/// `count` numbered lines.
fn lines(count: usize) -> String {
    (1..=count).map(|line| format!("line {line}\n")).collect()
}

/// Leave `f.txt` with a merge conflict between `main` and `other`.
fn conflict(repo: &Repo) {
    repo.git(&["switch", "-qc", "other"]);
    repo.write("f.txt", "theirs\n");
    repo.git(&["commit", "-qam", "theirs"]);
    repo.git(&["switch", "-q", "main"]);
    repo.write("f.txt", "ours\n");
    repo.git(&["commit", "-qam", "ours"]);
    let merge = std::process::Command::new("git")
        .args(["merge", "-q", "other"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert!(!merge.status.success());
}

/// Add the repository at `path` as a submodule named `lib`.
fn add_submodule(repo: &Repo, path: &Path) {
    let url = path.to_str().unwrap();
    repo.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        url,
        "lib",
    ]);
    repo.git(&["commit", "-qm", "add lib"]);
}
