//! What a workspace would have OMP run, and whether the person trusts it.
//!
//! OMP loads programs a project brings: extensions, hooks, tools, commands and
//! MCP servers. None of them runs before a person trusted the workspace, and a
//! decision holds for one state of it: it is saved with a digest of every file
//! listed here, so after any change to one of them it no longer counts.
//!
//! Listed are the files OMP itself finds, and the files of the project those
//! name by a path or, in Python, by the name of a module. Programs of the
//! computer and packages a project installed are not part of it, unless an
//! extension brings its own.
use super::{launch::argument, python, settings};
use crate::{
    Driver,
    state::{State, error},
};
use aidex_core::{CancelToken, Timestamp};
use aidex_native_sessions::{RuntimeError, digest};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{ErrorKind, Read},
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
/// What a file with a program in it is called, for a name without a folder.
const PROGRAMS: [&str; 50] = [
    "ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs", "node", "wasm", "py", "pyw", "pyc",
    "pyz", "sh", "bash", "zsh", "fish", "ksh", "rb", "pl", "php", "lua", "ps1", "psm1", "cmd",
    "bat", "vbs", "exe", "dll", "so", "dylib", "jar", "java", "kts", "groovy", "scala", "go", "rs",
    "swift", "dart", "ex", "exs", "r", "jl", "awk", "tcl", "nu", "mk", "sql",
];
/// What a file is called that holds a text, data, a picture or a packed folder.
/// These change with the work on a project, so one that is only named by its
/// path does not count. A file with any other ending does.
const DATA: [&str; 61] = [
    "md", "markdown", "txt", "rst", "adoc", "log", "diff", "patch", "json", "jsonc", "json5",
    "jsonl", "ndjson", "csv", "tsv", "xml", "yml", "yaml", "toml", "lock", "map", "snap", "db",
    "sqlite", "sqlite3", "parquet", "html", "htm", "css", "scss", "sass", "less", "svg", "png",
    "jpg", "jpeg", "gif", "webp", "avif", "bmp", "ico", "mp3", "mp4", "mov", "wav", "webm", "ogg",
    "flac", "pdf", "woff", "woff2", "ttf", "otf", "eot", "tar", "gz", "tgz", "bz2", "xz", "zst",
    "7z",
];
/// Where a package names its extensions, and what its package manager starts.
const MANIFEST: &str = "package.json";
/// What Windows adds to the name of a program, also when there is a file with
/// just that name.
const PROGRAM_ENDINGS: [&str; 4] = [".com", ".exe", ".bat", ".cmd"];
const JAVASCRIPT: [&str; 4] = [".js", ".jsx", ".mjs", ".cjs"];
/// What can follow a path in an import.
const IMPORT_ENDINGS: [&str; 19] = [
    ".ts",
    ".tsx",
    ".mts",
    ".cts",
    ".js",
    ".jsx",
    ".mjs",
    ".cjs",
    ".json",
    ".node",
    "/package.json",
    "/index.ts",
    "/index.tsx",
    "/index.mts",
    "/index.cts",
    "/index.js",
    "/index.jsx",
    "/index.mjs",
    "/index.cjs",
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
/// Whether what `workspace` has now is what a person trusted. It is not, once
/// `cancel` stops the look at it.
pub(crate) fn trusted(
    state: &State,
    driver: Driver,
    workspace_id: &str,
    workspace: &Path,
    cancel: &CancelToken,
) -> Result<bool, RuntimeError> {
    let decision = decision(state, driver, workspace_id)?.filter(|decision| decision.trusted);
    // What cannot be checked is not what was trusted.
    Ok(decision.is_some_and(|decision| {
        Inventory::of(workspace, cancel).is_ok_and(|now| now.digest() == decision.digest)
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
    let inventory = Inventory::of(workspace, &CancelToken::new())?;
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
    if Inventory::of(workspace, &CancelToken::new())?.digest() != digest {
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
    /// Those listed on their own, and whether as something that says what else
    /// runs. Such a file counts as that whatever it is besides.
    listed: BTreeSet<(String, bool)>,
    items: Vec<TrustItem>,
    /// Folders already seen as what they are, so links in a circle end.
    folders: BTreeSet<(PathBuf, Option<TrustKind>)>,
    /// Extensions a setting or a package names, still to be looked at.
    named: Vec<PathBuf>,
    /// Files whose text can name others.
    texts: Vec<(PathBuf, TrustKind, String)>,
    /// Folders a server gives Python to look for modules in.
    modules: Vec<PathBuf>,
    /// The names in each folder something was looked for in, or `None` when it
    /// cannot be listed.
    names: BTreeMap<PathBuf, Option<BTreeSet<String>>>,
    bytes: u64,
    lookups: usize,
    /// Ends the look at a workspace nobody waits for any more.
    cancel: CancelToken,
}
fn too_much() -> RuntimeError {
    error(
        "trust_unavailable",
        "This workspace has more for OMP to run than AiDEX can check, so none of it runs",
    )
}
impl Inventory {
    fn of(workspace: &Path, cancel: &CancelToken) -> Result<Self, RuntimeError> {
        let root = workspace
            .canonicalize()
            .map_err(|_| error("trust_unavailable", "The workspace is not available"))?;
        let mut found = Self {
            // Without the prefix Windows adds, as projects write paths.
            root: PathBuf::from(argument(&root)),
            files: BTreeMap::new(),
            listed: BTreeSet::new(),
            items: vec![],
            folders: BTreeSet::new(),
            named: vec![],
            texts: vec![],
            modules: vec![],
            names: BTreeMap::new(),
            bytes: 0,
            lookups: 0,
            cancel: cancel.clone(),
        };
        for (names, kind) in [
            (SETTINGS.as_slice(), TrustKind::Settings),
            (SERVERS.as_slice(), TrustKind::Server),
        ] {
            for name in names {
                found.file(kind, &found.root.join(name))?;
            }
        }
        for (folder, kind) in FOLDERS {
            found.folder(kind, &found.root.join(folder), 0)?;
        }
        loop {
            found.goes_on()?;
            if let Some(path) = found.named.pop() {
                found.extension(&path)?;
            } else if let Some((file, kind, text)) = found.texts.pop() {
                found.search(&file, kind, &text)?;
            } else {
                return Ok(found);
            }
        }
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
    /// OMP may run something because of `path` that AiDEX does not see.
    fn unclear(&self, path: &Path) -> RuntimeError {
        error(
            "trust_unavailable",
            &format!(
                "AiDEX cannot tell what {} has OMP run, so nothing of this workspace runs",
                self.name(path)
            ),
        )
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
        let Some(entries) = self.enter(folder, Some(kind), depth)? else {
            return Ok(());
        };
        // OMP asks the folder of an extension, and each one in it, what to
        // load.
        if kind == TrustKind::Extension && depth <= 1 {
            self.manifest(&folder.join(MANIFEST))?;
        }
        for path in entries {
            if !path.is_dir() {
                // Here it is text for the model, which runs nothing, unless
                // something names it.
                if !ends(&path, "md") {
                    self.file(kind, &path)?;
                }
            } else if path.ends_with("node_modules") {
                let before = self.files.len();
                if kind == TrustKind::Extension && depth == 0 {
                    self.manifest(&path.join(MANIFEST))?;
                }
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
        for path in self.enter(folder, None, depth)?.unwrap_or_default() {
            if path.is_dir() {
                self.packages(&path, depth + 1)?;
            } else {
                self.read(&path)?;
            }
        }
        Ok(())
    }
    /// What is in `folder`, in order, unless that was seen before.
    fn enter(
        &mut self,
        folder: &Path,
        kind: Option<TrustKind>,
        depth: usize,
    ) -> Result<Option<Vec<PathBuf>>, RuntimeError> {
        if !folder.is_dir() {
            return Ok(None);
        }
        if depth > MAX_DEPTH {
            return Err(too_much());
        }
        let place = folder.canonicalize().map_err(|_| too_much())?;
        if !self.folders.insert((place, kind)) {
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
        // Two such names can look the same in the list.
        if paths.iter().any(|path| path.to_str().is_none()) {
            return Err(self.unclear(folder));
        }
        Ok(Some(paths))
    }
    /// Take in and list one file, once.
    fn file(&mut self, kind: TrustKind, path: &Path) -> Result<(), RuntimeError> {
        let says = matches!(kind, TrustKind::Settings | TrustKind::Server);
        let name = self.name(path);
        let seen = |says| self.listed.contains(&(name.clone(), says));
        if seen(true) || !says && seen(false) {
            return Ok(());
        }
        let Some(content) = self.read(path)? else {
            return Ok(());
        };
        self.listed.insert((name, says));
        let text = (content.len() <= MAX_SEARCHED).then(|| text(&content));
        if text.is_none() && says {
            return Err(too_much());
        }
        if kind == TrustKind::Settings {
            self.settings(path, text.as_deref().unwrap_or_default())?;
        }
        if kind == TrustKind::Server {
            self.servers(path, text.as_deref().unwrap_or_default())?;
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
    /// The content of a file, which counts from now on.
    fn read(&mut self, path: &Path) -> Result<Option<Vec<u8>>, RuntimeError> {
        self.goes_on()?;
        // Nothing but a file: reading a pipe would wait forever.
        if !path.is_file() {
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
        self.files.insert(self.name(path), sum.unwrap_or_default());
        Ok(Some(content))
    }
    /// List the servers a file starts or connects to.
    fn servers(&mut self, path: &Path, text: &str) -> Result<(), RuntimeError> {
        let item = |name: Option<&str>, command: Option<String>| TrustItem {
            kind: TrustKind::Server,
            path: self.name(path),
            name: name.map(str::to_owned),
            command,
            files: None,
        };
        let mut modules = vec![];
        let items = match settings::json(text).map_err(|_| self.unclear(path))? {
            // Nothing for now, but a file the person should know of.
            None => vec![item(None, None)],
            Some(value) => value["mcpServers"]
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(_, server)| server["enabled"] != false)
                .map(|(name, server)| {
                    let folders = server["env"]["PYTHONPATH"].as_str().unwrap_or_default();
                    let start = self.root.join(server["cwd"].as_str().map_or("", bare));
                    modules.extend(std::env::split_paths(folders).filter_map(|folder| {
                        let folder = self.place(&start, bare(&folder.to_string_lossy()))?;
                        Some(plain(&folder))
                    }));
                    item(Some(&short(name)), Some(command(server)))
                })
                .collect(),
        };
        self.modules.extend(modules);
        for item in items {
            self.list(item)?;
        }
        Ok(())
    }
    /// Take in the files of the project that the text of `file` names.
    fn search(&mut self, file: &Path, kind: TrustKind, text: &str) -> Result<(), RuntimeError> {
        let beside = file.parent().unwrap_or(&self.root).to_owned();
        let value = match settings::json(text) {
            _ if !ends(file, "json") => None,
            Err(_) if matches!(kind, TrustKind::Settings | TrustKind::Server) => {
                return Err(self.unclear(file));
            }
            value => value.unwrap_or_default(),
        };
        let mut names = BTreeSet::new();
        match &value {
            Some(value) => {
                settings::strings(value, &mut names);
                // What a package is loaded by, which can lack its ending.
                let main = value["main"].as_str().filter(|_| file.ends_with(MANIFEST));
                names.extend(main.map(|main| format!("./{main}")));
            }
            None => settings::words(text, &mut names),
        }
        // A program finds its imports from where it is, not from a link to it.
        let mut places = vec![beside.clone()];
        if let Some(place) = file.canonicalize().ok().as_deref().and_then(Path::parent) {
            places.push(PathBuf::from(argument(place)));
        }
        places.push(self.root.clone());
        places.dedup();
        if kind == TrustKind::Server {
            let servers = value
                .iter()
                .flat_map(|value| value["mcpServers"].as_object());
            for (_, server) in servers.flatten() {
                self.server(server, &places, &mut names)?;
            }
        }
        for name in names {
            self.goes_on()?;
            let name = bare(&name);
            if name.is_empty() || name.len() > 1024 || name.contains("://") {
                continue;
            }
            // A folder on the way to something, unless it is what is loaded.
            if name.chars().all(|c| "./\\".contains(c)) && !imports(text, name) {
                continue;
            }
            let path = Path::new(name);
            let slash = name.contains(['/', '\\']);
            let ending = path.extension().map(|ending| ending.to_string_lossy());
            let ending = ending.map(|ending| ending.to_ascii_lowercase());
            let program = match ending.as_deref() {
                Some(ending) if slash => !DATA.contains(&ending),
                Some(ending) => PROGRAMS.contains(&ending),
                None => slash,
            } || (kind == TrustKind::Server && path.ends_with(MANIFEST));
            let import = name.starts_with("./")
                || name.starts_with("../")
                || kind == TrustKind::Server && path.is_absolute();
            if !program && !import {
                continue;
            }
            for base in &places {
                self.look()?;
                let Some(path) = self.place(base, name) else {
                    continue;
                };
                if import {
                    self.module(TrustKind::File, &path)?;
                } else {
                    self.file(TrustKind::File, &path)?;
                }
            }
        }
        if ends(file, "py") || ends(file, "pyw") || python::runs(text) {
            self.python(text, &places)?;
        }
        Ok(())
    }
    /// Take in the modules of the project a Python program with this `text` in
    /// one of `places` imports. Python looks for them where the first program
    /// of a process is, which can be any folder above this one, and where a
    /// server tells it to. Many projects have theirs in `src`.
    fn python(&mut self, text: &str, places: &[PathBuf]) -> Result<(), RuntimeError> {
        let mut above = BTreeSet::new();
        for place in places {
            let folders = place.ancestors();
            let mine = folders.take_while(|f| f == place || f.starts_with(&self.root));
            above.extend(mine.flat_map(|folder| [folder.to_owned(), folder.join("src")]));
        }
        above.extend(self.modules.iter().cloned());
        for import in python::imports(text) {
            self.look()?;
            let folders: Vec<_> = match import.dots.checked_sub(1) {
                None => above.iter().cloned().collect(),
                Some(up) => places
                    .iter()
                    .filter_map(|place| place.ancestors().nth(up))
                    .map(Path::to_owned)
                    .collect(),
            };
            'folders: for mut folder in folders {
                if import.dots > 0 {
                    self.python_module(&folder, "__init__")?;
                }
                for name in &import.module {
                    self.python_module(&folder, name)?;
                    if !self
                        .names(&folder)
                        .is_some_and(|names| names.contains(name))
                    {
                        continue 'folders;
                    }
                    folder.push(name);
                }
                for name in &import.names {
                    self.python_module(&folder, name)?;
                }
            }
        }
        Ok(())
    }
    /// Take in what Python loads for the module `name` from `folder`: a file,
    /// or what a folder starts with. `*` is every module there.
    fn python_module(&mut self, folder: &Path, name: &str) -> Result<(), RuntimeError> {
        let start = if name == "*" { "" } else { name };
        // Python too finds nothing in a folder it cannot list.
        let names = self.names(folder).into_iter();
        let names = names.flat_map(|names| names.range(start.to_owned()..));
        let names = names.take_while(|entry| entry.starts_with(start));
        let mut found = vec![];
        for entry in names {
            let (module, ending) = entry.split_once('.').unwrap_or((entry, ""));
            // A module in machine code can say what it is for.
            let known = matches!(ending, "" | "py" | "pyw" | "pyc")
                || ending.ends_with("so")
                || ending.ends_with("pyd");
            if known && (start.is_empty() || module == name) {
                found.push((folder.join(entry), ending.is_empty()));
            }
        }
        for (path, package) in found {
            if !package {
                self.file(TrustKind::File, &path)?;
            } else if path.is_dir() {
                self.python_module(&path, "__init__")?;
            }
        }
        Ok(())
    }
    /// What is in `folder`, by name: nothing when there is no such folder, and
    /// `None` when it cannot be listed.
    fn names(&mut self, folder: &Path) -> Option<&BTreeSet<String>> {
        let list = || match fs::read_dir(folder) {
            Ok(entries) => {
                let names = entries.flatten().map(|entry| entry.file_name());
                Some(names.filter_map(|name| name.into_string().ok()).collect())
            }
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                Some(BTreeSet::new())
            }
            Err(_) => None,
        };
        let names = self.names.entry(folder.to_owned());
        names.or_insert_with(list).as_ref()
    }
    /// Whether there can be something at `path`, or at that with another
    /// ending. Most words in a program that look like a path lead nowhere, and
    /// this asks the system once for each folder.
    fn may_have(&mut self, path: &Path) -> bool {
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return true;
        };
        let name = name.to_string_lossy();
        // How systems compare other letters, and a dot at the end, differs.
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"._-@+".contains(&byte);
        if name.ends_with('.') || !name.bytes().all(plain) {
            return true;
        }
        let start = JAVASCRIPT
            .iter()
            .find_map(|ending| name.strip_suffix(ending));
        let start = start.unwrap_or(&name).as_bytes();
        self.names(folder).is_none_or(|names| {
            let mut starts = names.iter().filter_map(|n| n.as_bytes().get(..start.len()));
            starts.any(|there| there.eq_ignore_ascii_case(start))
        })
    }
    /// Take in the file that is loaded or run by the name `path`, which can be
    /// without its ending or a folder's own.
    fn module(&mut self, kind: TrustKind, path: &Path) -> Result<(), RuntimeError> {
        if !self.may_have(path) {
            return Ok(());
        }
        let whole = path.to_string_lossy();
        for ending in PROGRAM_ENDINGS {
            self.file(kind, &PathBuf::from(format!("{whole}{ending}")))?;
        }
        if path.is_file() {
            return self.file(kind, path);
        }
        // An import can name a TypeScript file by what it becomes.
        let stem = JAVASCRIPT
            .iter()
            .find_map(|ending| whole.strip_suffix(ending));
        for stem in [Some(&*whole), stem].into_iter().flatten() {
            for ending in IMPORT_ENDINGS {
                self.file(kind, &PathBuf::from(format!("{stem}{ending}")))?;
            }
        }
        Ok(())
    }
    /// Take in the programs and extensions the settings in `file` name. OMP
    /// looks from the workspace.
    fn settings(&mut self, file: &Path, text: &str) -> Result<(), RuntimeError> {
        let read = if ends(file, "json") {
            settings::json(text).map(|value| {
                let value = value.unwrap_or_default();
                let extensions = settings::entries(&value["extensions"]);
                let named = |list| settings::named(&value, list);
                (
                    named(&settings::PROGRAMS),
                    named(&settings::FOLDERS),
                    extensions,
                )
            })
        } else {
            let named = |list| settings::yaml_named(text, list);
            named(&settings::PROGRAMS).and_then(|programs| {
                let extensions = settings::yaml_extensions(text)?;
                Ok((programs, named(&settings::FOLDERS)?, extensions))
            })
        };
        let (programs, folders, extensions) = read.map_err(|_| self.unclear(file))?;
        for folder in folders {
            if let Some(path) = self.place(&self.root, folder.trim()) {
                self.folder(TrustKind::File, &path, 0)?;
            }
        }
        for program in programs {
            // One of the computer or of the project, or a command line.
            let mut names = BTreeSet::new();
            settings::strings(&Value::String(program), &mut names);
            for name in names {
                self.look()?;
                if let Some(path) = self.place(&self.root, &name) {
                    self.module(TrustKind::File, &path)?;
                }
            }
        }
        let absolute = |rest: &str| {
            rest.starts_with(['/', '\\', '~']) || rest.as_bytes().get(1) == Some(&b':')
        };
        for name in extensions {
            // OMP's home, which has nothing of the project, unless it leads out.
            if name.starts_with('~') && !name.contains("..") {
                continue;
            }
            // OMP takes these for something else than a path as it is.
            if name.starts_with(['~', ':'])
                || name.strip_prefix('@').is_some_and(absolute)
                || name.contains("://")
                || name.contains(|c: char| c.is_whitespace() && c != ' ')
            {
                return Err(self.unclear(file));
            }
            let path = self.root.join(name);
            // A package brings its servers along too.
            for servers in ["mcp.json", ".mcp.json"] {
                self.file(TrustKind::Server, &path.join(servers))?;
            }
            self.named.push(path);
        }
        Ok(())
    }
    /// Take in an extension: a file whatever its name, or a folder of which
    /// every file can be a part of it. The project chose it, so it counts
    /// wherever it is.
    fn extension(&mut self, path: &Path) -> Result<(), RuntimeError> {
        self.look()?;
        if path.is_dir() {
            self.folder(TrustKind::Extension, path, 0)
        } else {
            self.module(TrustKind::Extension, path)
        }
    }
    /// Take in the extensions a package names.
    fn manifest(&mut self, path: &Path) -> Result<(), RuntimeError> {
        let Some(content) = self.read(path)? else {
            return Ok(());
        };
        if content.len() > MAX_SEARCHED {
            return Err(too_much());
        }
        let value = settings::json(&text(&content)).map_err(|_| self.unclear(path))?;
        let folder = path.parent().unwrap_or(&self.root).to_owned();
        for name in ["omp", "pi"] {
            for entry in value
                .iter()
                .flat_map(|v| settings::entries(&v[name]["extensions"]))
            {
                self.named.push(folder.join(entry));
            }
        }
        Ok(())
    }
    /// Add to `names` what a server names from the folder it starts in or from
    /// one it is given, and the scripts a package manager starts. Take in the
    /// modules Python starts by their names.
    fn server(
        &mut self,
        server: &Value,
        places: &[PathBuf],
        names: &mut BTreeSet<String>,
    ) -> Result<(), RuntimeError> {
        let mut mine = BTreeSet::new();
        for part in ["command", "args", "env"] {
            settings::strings(&server[part], &mut mine);
        }
        let has = |names: &[&str]| names.iter().any(|name| mine.contains(*name));
        if has(&["npm", "pnpm", "yarn", "bun"]) || has(&["node", "tsx"]) && has(&["."]) {
            mine.extend([MANIFEST.to_owned(), "index.js".to_owned()]);
        }
        let below = |folder: &str, name: &str| match Path::new(name).is_absolute() {
            true => name.to_owned(),
            false => format!("{folder}/{name}"),
        };
        let start = below(".", server["cwd"].as_str().map_or("", bare));
        let mut folders = BTreeSet::new();
        for name in mine.iter().map(|name| below(&start, bare(name))) {
            self.look()?;
            let folder = Path::new(&name);
            if places.iter().any(|place| place.join(folder).is_dir()) {
                names.insert(below(&name, "__main__.py"));
                folders.insert(name);
            }
        }
        folders.insert(start);
        for folder in &folders {
            names.extend(mine.iter().map(|name| below(folder, bare(name))));
        }
        let args = server["args"].as_array().into_iter().flatten();
        let args: Vec<_> = args.filter_map(Value::as_str).collect();
        let starts = |place: &PathBuf| folders.iter().map(|f| plain(&place.join(f))).collect();
        let starts: Vec<Vec<_>> = places.iter().map(starts).collect();
        self.python(&args.join("\n"), &starts.concat())
    }
    fn goes_on(&self) -> Result<(), RuntimeError> {
        if self.cancel.is_stopped() {
            return Err(error("cancelled", "Runtime launch cancelled"));
        }
        Ok(())
    }
    fn look(&mut self) -> Result<(), RuntimeError> {
        self.lookups += 1;
        if self.lookups > MAX_LOOKUPS {
            return Err(too_much());
        }
        Ok(())
    }
    /// Where `name` is, seen from `base`. A whole path only counts when it leads
    /// into the project, since programs of the computer are not the project's.
    fn place(&self, base: &Path, name: &str) -> Option<PathBuf> {
        let path = base.join(name);
        if !Path::new(name).is_absolute() || plain(&path).starts_with(&self.root) {
            return Some(path);
        }
        let path = PathBuf::from(argument(&path.canonicalize().ok()?));
        path.starts_with(&self.root).then_some(path)
    }
}
/// Whether the name of `path` ends in `ending`.
fn ends(path: &Path, ending: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ending))
}
/// Whether a program with this `text` loads `name`.
fn imports(text: &str, name: &str) -> bool {
    ["from", "import", "import(", "require("]
        .iter()
        .any(|word| {
            ["\"", "'", "`"].iter().any(|quote| {
                text.contains(&format!("{word}{quote}{name}{quote}"))
                    || text.contains(&format!("{word} {quote}{name}{quote}"))
            })
        })
}
/// What `content` says. OMP too reads a byte that is no text as one that is
/// not known.
fn text(content: &[u8]) -> String {
    String::from_utf8_lossy(content).into_owned()
}
/// A path as it counts from the workspace: `$ANY_FOLDER/program` is taken from
/// there, and `${ANY:-program}` as what it is without the variable.
fn bare(name: &str) -> &str {
    let name = name.strip_prefix("file://").unwrap_or(name);
    let name = match name.strip_prefix('$') {
        Some(variable) => match (variable.split_once(":-"), variable.split_once('/')) {
            (Some((_, value)), _) => value,
            (None, Some((_, rest))) => rest,
            (None, None) => name,
        },
        None => name,
    };
    // What follows a folder a program looked up itself.
    let rest = name.strip_prefix('/');
    rest.filter(|rest| rest.starts_with("./") || rest.starts_with("../"))
        .unwrap_or(name)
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
fn short(text: &str) -> String {
    let mut short: String = text.chars().filter(|c| !c.is_control()).take(300).collect();
    if short.len() < text.len() {
        short.push('…');
    }
    short
}
/// What a server runs, or its address, without credentials. OMP also runs a
/// value of a variable or header that starts with `!`.
fn command(server: &Value) -> String {
    let words = [&server["command"], &server["url"]]
        .into_iter()
        .chain(server["args"].as_array().into_iter().flatten())
        .filter_map(Value::as_str);
    let runs = ["env", "headers"]
        .into_iter()
        .flat_map(|part| server[part].as_object().into_iter().flatten())
        .filter_map(|(_, value)| value.as_str())
        .filter(|value| value.starts_with('!'));
    let line = words.chain(runs).collect::<Vec<_>>().join(" ");
    short(&aidex_events::redact_text(&line))
}
