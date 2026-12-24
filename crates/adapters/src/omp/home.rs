//! Where OMP keeps its files. What lasts is on the drive, in one folder for
//! each runtime, `<drive>/private/runtimes/<runtime>/`:
//!
//! - `home/` is OMP's home folder: its settings, caches and databases.
//! - `natives/` holds the native addon OMP unpacks.
//! - `sessions/<conversation>/` holds one conversation and the long outputs
//!   OMP saved for it. AiDEX holds its lock while OMP has it open.
//!
//! What belongs to one process, its sockets, logs and temporary files, is in
//! the launch's temporary folder on the host and goes with it. OMP counts its
//! memories among those, so they are brought along and taken back.
use super::{credentials, cwd};
use crate::state::{error, unsafe_link};
use aidex_native_sessions::{RuntimeError, digest};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};
use zeroize::Zeroizing;
/// The conversation, in its own folder.
const CONVERSATION: &str = "aidex.jsonl";
/// Locked while a process of this conversation runs, and empty once what that
/// process left is settled.
const LOCK: &str = "in-use.lock";
/// What OMP keeps with its process state although it should last: its
/// memories and the key of the placeholders its transcripts can contain.
const KEPT_STATE: [&str; 2] = ["memories", "secret-placeholder.key"];
/// Only one thread at a time names a home's settings folder.
static NAMING: Mutex<()> = Mutex::new(());
fn unavailable(_: io::Error) -> RuntimeError {
    error(
        "state_unavailable",
        "OMP's folder on the drive is not available",
    )
}
/// Make `path` a folder only its owner may enter, unless it is one already.
/// A link would take OMP's files off the drive, so it is refused.
fn folder(path: &Path) -> Result<(), RuntimeError> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    match builder.create(path) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(unavailable(e)),
        _ => {}
    }
    let metadata = fs::symlink_metadata(path).map_err(unavailable)?;
    if unsafe_link(&metadata) || !metadata.is_dir() {
        return Err(error(
            "state_unavailable",
            "OMP's folder on the drive is a link or a file",
        ));
    }
    Ok(())
}
/// The folder of one runtime.
#[derive(Clone)]
pub(crate) struct Home {
    root: PathBuf,
}
impl Home {
    /// Names are digests, since two runtime ids can differ in case only.
    pub fn of(private: &Path, runtime: &str) -> Self {
        let name = &digest(runtime.as_bytes())[..16];
        Self {
            root: private.join("runtimes").join(name),
        }
    }
    /// Make the folders that are missing.
    pub fn prepare(&self) -> Result<(), RuntimeError> {
        folder(self.root.parent().unwrap())?;
        for path in [&self.root, &self.path(), &self.natives(), &self.sessions()] {
            folder(path)?;
        }
        Ok(())
    }
    /// OMP's home folder.
    pub fn path(&self) -> PathBuf {
        self.root.join("home")
    }
    pub fn natives(&self) -> PathBuf {
        self.root.join("natives")
    }
    fn sessions(&self) -> PathBuf {
        self.root.join("sessions")
    }
    /// The name of the folder with OMP's settings in its home. OMP also loads
    /// plugins from a folder of this name in a project, so it is a random one
    /// and never tells what a project would have to contain.
    pub fn settings_folder(&self) -> Result<String, RuntimeError> {
        let _guard = NAMING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut names: Vec<String> = fs::read_dir(self.path())
            .map_err(unavailable)?
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| {
                name.strip_prefix(".omp-")
                    .is_some_and(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()))
            })
            .collect();
        names.sort();
        if let Some(name) = names.into_iter().next() {
            return Ok(name);
        }
        let mut id = [0; 8];
        getrandom::fill(&mut id)
            .map_err(|_| error("state_unavailable", "No random numbers are available"))?;
        let name = format!(".omp-{:016x}", u64::from_be_bytes(id));
        folder(&self.path().join(&name))?;
        Ok(name)
    }
    /// The folder of the conversation a reference names by its snapshot.
    fn conversation(&self, snapshot: &str) -> Option<PathBuf> {
        let name = snapshot.strip_suffix(".sealed")?.rsplit('-').next()?;
        let name = name.get(..32)?;
        name.bytes()
            .all(|b| b.is_ascii_hexdigit())
            .then(|| self.sessions().join(name))
    }
    /// Delete one conversation, unless a process has it open.
    pub fn forget(&self, snapshot: &str) -> bool {
        let Some(folder) = self.conversation(snapshot) else {
            return false;
        };
        let Ok(lock) = lock(&folder) else {
            return false;
        };
        // Windows does not remove a folder with an open file in it.
        drop(lock);
        self.delete(&folder)
    }
    /// Delete the folder of a conversation nothing has open, and the images
    /// only it uses, which OMP keeps in one place for all conversations.
    fn delete(&self, conversation: &Path) -> bool {
        let images = self.images();
        let mine = named(conversation, &images);
        if fs::remove_dir_all(conversation).is_err() {
            return false;
        }
        if !mine.is_empty() {
            let shared = named(&self.sessions(), &mine);
            for (name, path) in mine {
                if !shared.contains_key(&name) {
                    let _ = fs::remove_file(path);
                }
            }
        }
        true
    }
    /// Take `secrets` out of the conversations a daemon that was killed left
    /// open, and delete one that cannot be cleaned.
    fn settle_abandoned(&self, secrets: &[Zeroizing<String>]) {
        if secrets.is_empty() {
            return;
        }
        for entry in fs::read_dir(self.sessions())
            .into_iter()
            .flatten()
            .flatten()
        {
            let folder = entry.path();
            let open = |m: fs::Metadata| m.is_file() && m.len() > 0;
            if !fs::symlink_metadata(folder.join(LOCK)).is_ok_and(open) {
                continue;
            }
            // Another process may still have it.
            let Ok(lock) = lock(&folder) else { continue };
            let clean = credentials::mask(&folder, secrets) && lock.set_len(0).is_ok();
            drop(lock);
            if !clean {
                self.delete(&folder);
            }
        }
    }
    /// The images OMP saved, by name.
    fn images(&self) -> BTreeMap<String, PathBuf> {
        let folder = self
            .settings_folder()
            .map(|name| self.path().join(name).join("agent/blobs"));
        let entries = folder.ok().and_then(|folder| fs::read_dir(folder).ok());
        entries
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let id = name.split('.').next()?;
                (id.len() == 64).then(|| (id.to_owned(), entry.path()))
            })
            .collect()
    }
    /// Delete everything OMP kept for this runtime.
    pub fn remove(&self) -> Result<(), RuntimeError> {
        match fs::symlink_metadata(&self.root) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Ok(m) if m.is_dir() && !unsafe_link(&m) => {
                fs::remove_dir_all(&self.root).map_err(unavailable)
            }
            _ => Err(error(
                "state_unavailable",
                "OMP's folder on the drive is a link or a file",
            )),
        }
    }
}
/// Those of `images` that a conversation below `folder` names.
fn named(folder: &Path, images: &BTreeMap<String, PathBuf>) -> BTreeMap<String, PathBuf> {
    let mut found = BTreeMap::new();
    if images.is_empty() {
        return found;
    }
    for file in files(folder) {
        if file.extension().is_none_or(|kind| kind != "jsonl") {
            continue;
        }
        let Ok(text) = fs::read(&file) else { continue };
        let text = String::from_utf8_lossy(&text);
        for (at, _) in text.match_indices("blob:sha256:") {
            let name = text.get(at + 12..at + 76).unwrap_or_default();
            if let Some(path) = images.get(name) {
                found.insert(name.to_owned(), path.clone());
            }
        }
    }
    found
}
/// Every file below `folder`. Links are neither listed nor followed.
pub(super) fn files(folder: &Path) -> Vec<PathBuf> {
    let mut found = vec![];
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                Ok(kind) if kind.is_file() => found.push(entry.path()),
                _ => {}
            }
        }
    }
    found
}
/// Hold a conversation for one process. The system lets go of it when this
/// daemon ends in any way.
fn lock(conversation: &Path) -> Result<fs::File, RuntimeError> {
    let busy = |_| error("runtime_busy", "This OMP conversation is still open");
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(conversation.join(LOCK))
        .map_err(unavailable)?;
    fs2::FileExt::try_lock_exclusive(&file).map_err(busy)?;
    Ok(file)
}
/// One process's hold on its conversation and on what it leaves.
pub(crate) struct Session {
    home: Home,
    /// Where OMP saves the conversation and its outputs.
    pub folder: PathBuf,
    /// The conversation's own file.
    pub file: PathBuf,
    /// The id OMP has to report for it.
    pub id: String,
    lock: Option<fs::File>,
    /// OMP's process state in the launch's temporary folder, and the settings
    /// folder on the drive its lasting parts belong to.
    state: PathBuf,
    agent: PathBuf,
    brought: BTreeMap<String, String>,
    /// What the process was given and must not leave in a file.
    pub secrets: Vec<Zeroizing<String>>,
    /// A saved reference names the conversation, so it outlives this process.
    pub referenced: bool,
    closed: bool,
}
/// How a process opens its conversation.
pub(crate) enum Opening<'a> {
    /// An empty one. `None` is one that is only needed for this launch.
    New(Option<&'a str>),
    /// The saved one as it was at `digest`. What came after that is kept when
    /// it belongs to the run being recovered.
    Saved {
        snapshot: &'a str,
        digest: &'a str,
        keep_later: bool,
    },
}
impl Session {
    /// Open a conversation in `workspace` for a process whose temporary folder
    /// is `temporary`. `settings` names the settings folder in the home.
    pub fn open(
        home: Home,
        settings: &str,
        temporary: &Path,
        workspace: &str,
        opening: &Opening,
    ) -> Result<Self, RuntimeError> {
        let missing = || {
            error(
                "resume_unavailable",
                "The saved OMP conversation is not on the drive",
            )
        };
        let (path, saved) = match opening {
            Opening::New(None) => (Some(temporary.join("session")), false),
            Opening::New(Some(snapshot)) => (home.conversation(snapshot), false),
            Opening::Saved { snapshot, .. } => (home.conversation(snapshot), true),
        };
        let path = path.ok_or_else(missing)?;
        if saved && !path.join(CONVERSATION).is_file() {
            return Err(missing());
        }
        folder(&path)?;
        let lock = lock(&path)?;
        lock.set_len(1).map_err(unavailable)?;
        let file = path.join(CONVERSATION);
        let id = match opening {
            Opening::New(_) => {
                // What an earlier start of the same run left.
                for entry in fs::read_dir(&path).map_err(unavailable)?.flatten() {
                    if entry.file_name() != LOCK {
                        remove(&entry.path()).map_err(unavailable)?;
                    }
                }
                cwd::seed(&file, workspace)?
            }
            Opening::Saved {
                digest, keep_later, ..
            } => cwd::reopen(&file, digest, *keep_later, workspace)?,
        };
        let state = temporary.join("state").join("omp");
        fs::create_dir_all(&state).map_err(unavailable)?;
        let agent = home.path().join(settings).join("agent");
        let mut session = Self {
            home,
            folder: path,
            file,
            id,
            lock: Some(lock),
            state,
            agent,
            brought: BTreeMap::new(),
            secrets: vec![],
            referenced: saved,
            closed: false,
        };
        session.bring().map_err(unavailable)?;
        Ok(session)
    }
    /// Copy the lasting parts of OMP's process state to where it looks for
    /// them. On Windows OMP uses the home for them.
    fn bring(&mut self) -> io::Result<()> {
        if cfg!(windows) {
            return Ok(());
        }
        settle(&self.agent.join(KEPT_STATE[0]))?;
        for part in parts(&self.agent) {
            let from = self.agent.join(&part);
            if let Some(content) = fingerprint(&from) {
                copy(&from, &self.state.join(&part))?;
                self.brought.insert(part, content);
            }
        }
        Ok(())
    }
    /// Take back what this process changed. Each part is replaced as a whole,
    /// so two conversations that end together never mix one database.
    fn take_back(&self) {
        if cfg!(windows) {
            return;
        }
        let mut now = parts(&self.state);
        now.extend(self.brought.keys().cloned());
        now.sort();
        now.dedup();
        for part in now {
            let from = self.state.join(&part);
            let content = fingerprint(&from);
            if content.as_ref() != self.brought.get(&part) {
                let _ = replace(&from, &self.agent.join(&part), content.is_some());
            }
        }
    }
    /// What identifies the conversation as it is now, wherever the drive is.
    pub fn digest(&self) -> Result<String, RuntimeError> {
        cwd::digest(&self.file)
    }
    /// Settle what the ended process leaves on the drive: its memories come
    /// back, no file keeps a credential it was given, and a conversation
    /// nothing refers to is deleted. The conversation goes too when a
    /// credential cannot be taken out of it.
    pub fn close(&mut self) {
        if std::mem::replace(&mut self.closed, true) {
            return;
        }
        let clean = credentials::mask(&self.folder, &self.secrets);
        if credentials::mask(&self.state, &self.secrets) {
            self.take_back();
        }
        if cfg!(windows) {
            // OMP has its memories and logs in the home there.
            for left in [
                self.agent.join(KEPT_STATE[0]),
                self.agent.with_file_name("logs"),
            ] {
                credentials::mask(&left, &self.secrets);
            }
        }
        credentials::clear(&self.agent.join("agent.db"));
        if let Some(lock) = self.lock.take() {
            let _ = lock.set_len(0);
        }
        self.home.settle_abandoned(&self.secrets);
        if !clean || !self.referenced {
            self.discard();
        }
    }
    /// Delete the conversation: nothing will continue it.
    pub fn discard(&mut self) {
        self.close();
        self.home.delete(&self.folder);
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}
/// The lasting parts below `folder`: each project's memories and each shared
/// store on its own, and the other files.
fn parts(folder: &Path) -> Vec<String> {
    let mut found = vec![];
    for kept in KEPT_STATE {
        let path = folder.join(kept);
        if !path.is_dir() {
            found.push(kept.to_owned());
            continue;
        }
        for entry in fs::read_dir(path).into_iter().flatten().flatten() {
            if let Ok(name) = entry.file_name().into_string()
                && !name.ends_with(STAGED)
            {
                found.push(format!("{kept}/{name}"));
            }
        }
    }
    found
}
/// Digest of a file, or of a folder's files and their names; `None` without
/// either.
fn fingerprint(path: &Path) -> Option<String> {
    let kind = fs::symlink_metadata(path).ok()?;
    let mut all = if kind.is_file() {
        vec![path.to_owned()]
    } else if kind.is_dir() {
        files(path)
    } else {
        return None;
    };
    all.sort();
    let mut whole = Sha256::new();
    for file in all {
        let name = file.strip_prefix(path).unwrap_or(&file).to_string_lossy();
        whole.update((name.len() as u64).to_be_bytes());
        whole.update(name.as_bytes());
        let mut content = Sha256::new();
        let mut file = fs::File::open(&file).ok()?;
        let mut buffer = vec![0; 64 * 1024];
        loop {
            match file.read(&mut buffer).ok()? {
                0 => break,
                read => content.update(&buffer[..read]),
            }
        }
        whole.update(content.finalize());
    }
    Some(format!("{:x}", whole.finalize()))
}
/// Copy a file, or a folder's files.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let all = if from.is_dir() {
        fs::create_dir_all(to)?;
        files(from)
    } else {
        vec![from.to_owned()]
    };
    for file in all {
        let to = match file.strip_prefix(from) {
            Ok(rest) if !rest.as_os_str().is_empty() => to.join(rest),
            _ => to.to_owned(),
        };
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&file, to)?;
    }
    Ok(())
}
/// The name of a copy that is not in its place yet.
const STAGED: &str = ".aidex-new";
fn remove(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(kind) if kind.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(_) => Ok(()),
    }
}
/// Put `from` in the place of `to`, or only remove `to`. The copy is complete
/// before the old one goes.
fn replace(from: &Path, to: &Path, exists: bool) -> io::Result<()> {
    let mut staged = to.as_os_str().to_owned();
    staged.push(STAGED);
    let staged = PathBuf::from(staged);
    remove(&staged)?;
    if exists {
        copy(from, &staged)?;
    }
    remove(to)?;
    if exists {
        fs::rename(&staged, to)?;
    }
    Ok(())
}
/// Finish the replacements in `folder` a crash or a pulled drive cut short.
fn settle(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let staged = entry.path();
        if let Some(name) = entry.file_name().to_str()
            && let Some(name) = name.strip_suffix(STAGED)
        {
            // The old one was still there, so the copy may be incomplete.
            if fs::symlink_metadata(folder.join(name)).is_ok() {
                remove(&staged)?;
            } else {
                fs::rename(&staged, folder.join(name))?;
            }
        }
    }
    Ok(())
}
