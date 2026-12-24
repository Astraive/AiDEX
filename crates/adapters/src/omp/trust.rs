//! What a workspace would have OMP run, and whether the person trusts it.
//!
//! OMP loads programs a project brings: extensions, hooks, tools, commands and
//! MCP servers. None of them runs before a person trusted the workspace, and a
//! decision holds for one state of it: it is saved with a digest of every file
//! listed here, so after any change to one of them it no longer counts.
//!
//! Listed are the files OMP itself finds, and the files of the project those
//! name by a path. Programs of the computer and packages a project installed
//! are not part of it, unless an extension brings its own.
use super::launch::argument;
use crate::{
    Driver,
    state::{State, error},
};
use aidex_core::Timestamp;
use aidex_native_sessions::{RuntimeError, digest};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
    sync::{Mutex, PoisonError},
};
use zeroize::Zeroizing;
/// The sealed record of the decisions.
const RECORD: &str = "workspace-trust.sealed";
/// The oldest decision goes when there are more.
const MAX_DECISIONS: usize = 1000;
/// More than this is not checked, and what is not checked does not run.
const MAX_FILES: usize = 5000;
const MAX_LISTED: usize = 1000;
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_LOOKUPS: usize = 100_000;
const MAX_DEPTH: usize = 32;
/// A larger file is generated code, which has the files it needs in it.
const MAX_SEARCHED: usize = 1024 * 1024;
/// One change to the decisions at a time.
static DECIDING: Mutex<()> = Mutex::new(());
/// Where OMP finds programs in the root of a workspace. It takes commands from
/// the folders of other coding tools too, whatever else of them is off.
const FOLDERS: [(&str, TrustKind); 10] = [
    (".omp/extensions", TrustKind::Extension),
    (".claude/extensions", TrustKind::Extension),
    (".omp/hooks", TrustKind::Hook),
    (".claude/hooks", TrustKind::Hook),
    (".omp/tools", TrustKind::Tool),
    (".claude/tools", TrustKind::Tool),
    (".omp/commands", TrustKind::Command),
    (".claude/commands", TrustKind::Command),
    (".codex/commands", TrustKind::Command),
    (".gemini/commands", TrustKind::Command),
];
const SETTINGS: [&str; 3] = [
    ".omp/config.yml",
    ".omp/settings.json",
    ".claude/settings.json",
];
const SERVERS: [&str; 6] = [
    ".omp/mcp.json",
    ".omp/.mcp.json",
    ".claude/mcp.json",
    ".claude/.mcp.json",
    "mcp.json",
    ".mcp.json",
];
/// What a file with a program in it is called.
const PROGRAMS: [&str; 20] = [
    "ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs", "py", "sh", "bash", "zsh", "rb", "pl",
    "php", "lua", "ps1", "cmd", "bat", "exe",
];
/// Where a project says what its package manager starts.
const SCRIPTS: &str = "package.json";
/// What can follow a path in an import.
const IMPORT_ENDINGS: [&str; 10] = [
    ".ts",
    ".tsx",
    ".mts",
    ".cts",
    ".js",
    ".jsx",
    ".mjs",
    ".cjs",
    "/index.ts",
    "/index.js",
];
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustKind {
    Extension,
    Hook,
    Tool,
    Command,
    /// An MCP server OMP starts or connects to.
    Server,
    /// Settings that can name programs.
    Settings,
    /// A file another one names.
    File,
}
/// One thing a workspace would have OMP run.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct TrustItem {
    pub kind: TrustKind,
    /// From the workspace, with `/` between names.
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The command line or address of a server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// For a folder of packages, how many files it has.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustState {
    /// Nobody decided yet.
    Undecided,
    /// What is listed may run.
    Trusted,
    /// It may not.
    Untrusted,
    /// Something changed since the decision, so it does not count any more.
    Changed,
}
/// What a workspace would run and what was decided about it. Nothing of it
/// runs unless `state` is `Trusted`.
#[derive(Clone, Debug, Serialize)]
pub struct WorkspaceTrust {
    pub id: String,
    pub workspace_id: String,
    pub state: TrustState,
    /// Names exactly this state of the workspace. A decision has to bring it.
    pub digest: String,
    pub items: Vec<TrustItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decided_at: Option<Timestamp>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Decision {
    driver: Driver,
    workspace_id: String,
    digest: String,
    trusted: bool,
    decided_at: Timestamp,
}
/// The saved decisions. A record that cannot be read has none, so nothing runs
/// because of it, and the next decision starts a new one.
fn decisions(state: &State) -> Result<Vec<Decision>, RuntimeError> {
    match state.read(RECORD) {
        Ok(bytes) => Ok(bytes
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()),
        Err(e) if e.code == "state_corrupt" => Ok(vec![]),
        Err(e) => Err(e),
    }
}
fn decision(
    state: &State,
    driver: Driver,
    workspace_id: &str,
) -> Result<Option<Decision>, RuntimeError> {
    let mine = |d: &Decision| d.driver == driver && d.workspace_id == workspace_id;
    Ok(decisions(state)?.into_iter().find(mine))
}
/// Whether what `workspace` has now is what a person trusted.
pub(crate) fn trusted(
    state: &State,
    driver: Driver,
    workspace_id: &str,
    workspace: &Path,
) -> Result<bool, RuntimeError> {
    let decision = decision(state, driver, workspace_id)?.filter(|decision| decision.trusted);
    // What cannot be checked is not what was trusted.
    Ok(decision.is_some_and(|decision| {
        Inventory::of(workspace).is_ok_and(|inventory| inventory.digest() == decision.digest)
    }))
}
/// What `workspace` would run and what was decided about it.
pub(crate) fn get(
    state: &State,
    driver: Driver,
    id: &str,
    workspace_id: &str,
    workspace: &Path,
) -> Result<WorkspaceTrust, RuntimeError> {
    let decision = decision(state, driver, workspace_id)?;
    let inventory = Inventory::of(workspace)?;
    let digest = inventory.digest();
    Ok(WorkspaceTrust {
        id: id.into(),
        workspace_id: workspace_id.into(),
        state: match &decision {
            None => TrustState::Undecided,
            Some(decision) if decision.digest != digest => TrustState::Changed,
            Some(decision) if decision.trusted => TrustState::Trusted,
            Some(_) => TrustState::Untrusted,
        },
        digest,
        items: inventory.listed(),
        decided_at: decision.map(|decision| decision.decided_at),
    })
}
/// Save a decision about the state of `workspace` that `digest` names.
pub(crate) fn set(
    state: &State,
    driver: Driver,
    id: &str,
    workspace_id: &str,
    workspace: &Path,
    trusted: bool,
    digest: &str,
) -> Result<WorkspaceTrust, RuntimeError> {
    let _guard = DECIDING.lock().unwrap_or_else(PoisonError::into_inner);
    if Inventory::of(workspace)?.digest() != digest {
        return Err(error(
            "conflict",
            "The workspace changed. Look at what it would run again.",
        ));
    }
    let mut all = decisions(state)?;
    all.retain(|d| d.driver != driver || d.workspace_id != workspace_id);
    all.push(Decision {
        driver,
        workspace_id: workspace_id.into(),
        digest: digest.into(),
        trusted,
        decided_at: Timestamp::now(),
    });
    let old = all.len().saturating_sub(MAX_DECISIONS);
    let bytes = serde_json::to_vec(&all[old..])
        .map_err(|_| error("state_unavailable", "The decision cannot be saved"))?;
    state.write(RECORD, &Zeroizing::new(bytes))?;
    get(state, driver, id, workspace_id, workspace)
}
/// The programs a workspace brings for OMP.
struct Inventory {
    root: PathBuf,
    /// The digest of each file, by its path from the workspace.
    files: BTreeMap<String, String>,
    items: Vec<TrustItem>,
    /// Folders already seen, so links in a circle end.
    folders: BTreeSet<PathBuf>,
    /// Files whose text can name others.
    texts: Vec<(PathBuf, TrustKind, String)>,
    bytes: u64,
    lookups: usize,
}
fn too_much() -> RuntimeError {
    error(
        "trust_unavailable",
        "This workspace has more for OMP to run than AiDEX can check, so none of it runs",
    )
}
impl Inventory {
    fn of(workspace: &Path) -> Result<Self, RuntimeError> {
        let root = workspace
            .canonicalize()
            .map_err(|_| error("trust_unavailable", "The workspace is not available"))?;
        let mut found = Self {
            // Without the prefix Windows adds, as projects write paths.
            root: PathBuf::from(argument(&root)),
            files: BTreeMap::new(),
            items: vec![],
            folders: BTreeSet::new(),
            texts: vec![],
            bytes: 0,
            lookups: 0,
        };
        for (folder, kind) in FOLDERS {
            found.folder(kind, &found.root.join(folder), 0)?;
        }
        for (names, kind) in [
            (SETTINGS.as_slice(), TrustKind::Settings),
            (SERVERS.as_slice(), TrustKind::Server),
        ] {
            for name in names {
                found.file(kind, &found.root.join(name))?;
            }
        }
        while let Some((file, kind, text)) = found.texts.pop() {
            found.named(&file, kind, &text)?;
        }
        Ok(found)
    }
    /// What is the same as long as every listed file is.
    fn digest(&self) -> String {
        let mut whole = String::from("aidex-workspace-trust-1\n");
        for (path, content) in &self.files {
            whole.push_str(&format!("{} {path} {content}\n", path.len()));
        }
        digest(whole.as_bytes())
    }
    fn listed(mut self) -> Vec<TrustItem> {
        self.items.sort();
        self.items
    }
    /// How a path is listed: from the workspace, also when it is outside.
    fn name(&self, path: &Path) -> String {
        let path = plain(path);
        let (mut from, mut to) = (self.root.components(), path.components());
        let (mut up, mut rest) = (0, vec![]);
        loop {
            match (from.next(), to.next()) {
                (Some(a), Some(b)) if a == b && up == 0 && rest.is_empty() => {}
                (None, None) => break,
                (a, b) => {
                    up += usize::from(a.is_some());
                    rest.extend(b.map(|name| name.as_os_str().to_string_lossy().into_owned()));
                }
            }
        }
        let mut names = vec!["..".to_owned(); up];
        names.append(&mut rest);
        names.join("/")
    }
    fn list(&mut self, item: TrustItem) -> Result<(), RuntimeError> {
        if self.items.len() >= MAX_LISTED {
            return Err(too_much());
        }
        self.items.push(item);
        Ok(())
    }
    /// Take in every file below `folder`. OMP follows links, so this does too.
    fn folder(&mut self, kind: TrustKind, folder: &Path, depth: usize) -> Result<(), RuntimeError> {
        let Some(entries) = self.enter(folder, depth)? else {
            return Ok(());
        };
        for path in entries {
            if !path.is_dir() {
                self.file(kind, &path)?;
            } else if path.ends_with("node_modules") {
                let before = self.files.len();
                self.packages(&path, depth + 1)?;
                self.list(TrustItem {
                    kind,
                    path: self.name(&path),
                    name: None,
                    command: None,
                    files: Some(self.files.len() - before),
                })?;
            } else {
                self.folder(kind, &path, depth + 1)?;
            }
        }
        Ok(())
    }
    /// The packages an extension brings. They count, but are not listed one by
    /// one.
    fn packages(&mut self, folder: &Path, depth: usize) -> Result<(), RuntimeError> {
        for path in self.enter(folder, depth)?.unwrap_or_default() {
            if path.is_dir() {
                self.packages(&path, depth + 1)?;
            } else {
                self.read(&path)?;
            }
        }
        Ok(())
    }
    /// What is in `folder`, in order, unless that was seen before.
    fn enter(&mut self, folder: &Path, depth: usize) -> Result<Option<Vec<PathBuf>>, RuntimeError> {
        if !folder.is_dir() {
            return Ok(None);
        }
        if depth > MAX_DEPTH {
            return Err(too_much());
        }
        let place = folder.canonicalize().map_err(|_| too_much())?;
        if !self.folders.insert(place) {
            return Ok(None);
        }
        let Ok(entries) = fs::read_dir(folder) else {
            // OMP cannot read it either. It counts once it can be read.
            self.files.insert(self.name(folder), String::new());
            return Ok(None);
        };
        let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
        // What Finder leaves behind is not the project's.
        paths.retain(|path| !path.ends_with(".DS_Store"));
        paths.sort();
        Ok(Some(paths))
    }
    /// Take in one file, once.
    fn file(&mut self, kind: TrustKind, path: &Path) -> Result<(), RuntimeError> {
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("md"))
        {
            // Text for the model, which runs nothing.
            return Ok(());
        }
        let Some(content) = self.read(path)? else {
            return Ok(());
        };
        let text = (content.len() <= MAX_SEARCHED)
            .then(|| String::from_utf8(content).ok())
            .flatten();
        if kind == TrustKind::Server {
            self.servers(path, text.as_deref())?;
        } else {
            self.list(TrustItem {
                kind,
                path: self.name(path),
                name: None,
                command: None,
                files: None,
            })?;
        }
        if let Some(text) = text {
            self.texts.push((path.to_owned(), kind, text));
        }
        Ok(())
    }
    /// The content of a file that is not taken in yet.
    fn read(&mut self, path: &Path) -> Result<Option<Vec<u8>>, RuntimeError> {
        let name = self.name(path);
        // Nothing but a file: reading a pipe would wait forever.
        if self.files.contains_key(&name) || !path.is_file() {
            return Ok(None);
        }
        let left = MAX_BYTES - self.bytes;
        let mut content = vec![];
        let read = fs::File::open(path)
            .and_then(|file| file.take(left + 1).read_to_end(&mut content))
            .is_ok();
        self.bytes += content.len() as u64;
        if self.files.len() >= MAX_FILES || self.bytes > MAX_BYTES {
            return Err(too_much());
        }
        let sum = read.then(|| format!("{:x}", Sha256::digest(&content)));
        self.files.insert(name, sum.unwrap_or_default());
        Ok(Some(content))
    }
    /// List the servers a file starts or connects to.
    fn servers(&mut self, path: &Path, text: Option<&str>) -> Result<(), RuntimeError> {
        let item = |name: Option<&str>, command: Option<String>| TrustItem {
            kind: TrustKind::Server,
            path: self.name(path),
            name: name.map(str::to_owned),
            command,
            files: None,
        };
        let parsed = text.and_then(|text| serde_json::from_str::<Value>(text).ok());
        let items = match &parsed {
            // OMP may still find something in it.
            None => vec![item(None, None)],
            Some(value) => value["mcpServers"]
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(_, server)| server["enabled"] != false)
                .map(|(name, server)| item(Some(&short(name)), Some(command(server))))
                .collect(),
        };
        for item in items {
            self.list(item)?;
        }
        Ok(())
    }
    /// Take in the files of the project that the text of `file` names.
    fn named(&mut self, file: &Path, kind: TrustKind, text: &str) -> Result<(), RuntimeError> {
        let beside = file.parent().unwrap_or(&self.root).to_owned();
        let config = matches!(kind, TrustKind::Settings | TrustKind::Server);
        let mut names = BTreeSet::new();
        let (mut extensions, mut listed_as) = (BTreeSet::new(), TrustKind::Extension);
        let parsed = config.then(|| serde_json::from_str::<Value>(text).ok());
        match parsed.flatten() {
            Some(value) => {
                strings(&value, &mut names);
                strings(&value["extensions"], &mut extensions);
                for (_, server) in value["mcpServers"].as_object().into_iter().flatten() {
                    from_folder(server, &mut names);
                }
            }
            None => {
                words(text, &mut names);
                // Without reading YAML, any word can be the name of one, and
                // which of the files are extensions is not known.
                if text.contains("extensions") {
                    extensions = names.clone();
                    listed_as = TrustKind::File;
                }
            }
        }
        if kind == TrustKind::Settings {
            for name in &extensions {
                self.extension(name, listed_as)?;
            }
        }
        for name in names {
            // `$ANY_FOLDER/program` is taken from the workspace.
            let name = match name.strip_prefix('$').and_then(|rest| rest.split_once('/')) {
                Some((_, rest)) => rest,
                None => name.trim_start_matches("file://"),
            };
            if name.is_empty() || name.len() > 1024 || name.contains("://") {
                continue;
            }
            let path = Path::new(name);
            let slash = name.contains(['/', '\\']);
            let program = match path.extension().and_then(|e| e.to_str()) {
                Some(ending) => PROGRAMS.contains(&ending.to_ascii_lowercase().as_str()),
                None => slash,
            } || (kind == TrustKind::Server && path.ends_with(SCRIPTS));
            let import = name.starts_with("./") || name.starts_with("../");
            if !program && !import {
                continue;
            }
            for base in [&beside, &self.root.clone()] {
                self.look()?;
                let path = base.join(path);
                // Programs of the computer are not the project's.
                if Path::new(name).is_absolute() && !self.inside(&path) {
                    continue;
                }
                if path.is_file() {
                    if program {
                        self.file(TrustKind::File, &path)?;
                    }
                } else if import {
                    let whole = path.to_string_lossy();
                    // An import can name a TypeScript file by what it becomes.
                    let stem = whole.strip_suffix(".js").unwrap_or(&whole);
                    for ending in IMPORT_ENDINGS {
                        let path = PathBuf::from(format!("{stem}{ending}"));
                        if path.is_file() {
                            self.file(TrustKind::File, &path)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
    /// Take in what the `extensions` setting names: a file, or a folder of
    /// which every file can be a part of it. OMP looks from the workspace.
    fn extension(&mut self, name: &str, file: TrustKind) -> Result<(), RuntimeError> {
        self.look()?;
        let path = self.root.join(name);
        if Path::new(name).is_absolute() && !self.inside(&path) {
            return Ok(());
        }
        if path.is_dir() {
            self.folder(TrustKind::Extension, &path, 0)
        } else {
            self.file(file, &path)
        }
    }
    fn look(&mut self) -> Result<(), RuntimeError> {
        self.lookups += 1;
        if self.lookups > MAX_LOOKUPS {
            return Err(too_much());
        }
        Ok(())
    }
    fn inside(&self, path: &Path) -> bool {
        plain(path).starts_with(&self.root)
            || path
                .canonicalize()
                .is_ok_and(|path| Path::new(&argument(&path)).starts_with(&self.root))
    }
}
/// `path` without `.` and `..`.
fn plain(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if plain.file_name().is_some() => {
                plain.pop();
            }
            part => plain.push(part),
        }
    }
    plain
}
/// Every text in a JSON value, whole and in words.
fn strings(value: &Value, names: &mut BTreeSet<String>) {
    match value {
        Value::String(text) => {
            names.insert(text.clone());
            words(text, names);
        }
        Value::Array(values) => values.iter().for_each(|value| strings(value, names)),
        Value::Object(values) => values.iter().for_each(|(name, value)| {
            names.insert(name.clone());
            strings(value, names);
        }),
        _ => {}
    }
}
/// What in `text` can be a path: its words, and what is in quotes on one line.
fn words(text: &str, names: &mut BTreeSet<String>) {
    let quotes = ['"', '\'', '`'];
    for line in text.lines() {
        // A folder in a variable is one word with what follows it.
        let line = line.replace("${", "$").replace("}/", "/");
        let end = |c: char| c.is_whitespace() || quotes.contains(&c) || "()[]{}<>,;|&=".contains(c);
        let words = line.split(end).chain(line.split(quotes));
        names.extend(
            words
                .map(|word| word.trim().trim_end_matches(':'))
                .filter(|word| !word.is_empty())
                .map(str::to_owned),
        );
    }
}
/// What a server that starts in another folder names from there, and the
/// scripts a package manager starts.
fn from_folder(server: &Value, names: &mut BTreeSet<String>) {
    let mut mine = BTreeSet::new();
    strings(&server["command"], &mut mine);
    strings(&server["args"], &mut mine);
    let scripts = ["npm", "pnpm", "yarn", "bun"];
    let mut found: Vec<_> = mine
        .iter()
        .filter(|name| !Path::new(name).is_absolute())
        .cloned()
        .collect();
    if mine.iter().any(|name| scripts.contains(&name.as_str())) {
        found.push(SCRIPTS.into());
    }
    let folder = server["cwd"].as_str().unwrap_or(".");
    names.extend(found.iter().map(|name| format!("{folder}/{name}")));
}
fn short(text: &str) -> String {
    let mut short: String = text.chars().filter(|c| !c.is_control()).take(300).collect();
    if short.len() < text.len() {
        short.push('…');
    }
    short
}
/// What a server runs, or its address, without credentials.
fn command(server: &Value) -> String {
    let words = [&server["command"], &server["url"]]
        .into_iter()
        .chain(server["args"].as_array().into_iter().flatten())
        .filter_map(Value::as_str);
    let line = words.collect::<Vec<_>>().join(" ");
    short(&aidex_events::redact_text(&line))
}
