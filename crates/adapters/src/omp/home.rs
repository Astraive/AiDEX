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
//! memories among those, so they are brought along and taken back: file by
//! file, only what this process changed, and by one process at a time.
use super::{credentials, cwd};
use crate::state::{error, unsafe_link};
use aidex_native_sessions::{RuntimeError, digest};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};
use zeroize::Zeroizing;
/// The conversation, in its own folder.
const CONVERSATION: &str = "aidex.jsonl";
/// Locked while a process of this conversation runs, and empty once what that
/// process left is settled.
const LOCK: &str = "in-use.lock";
/// How long to wait for a conversation another process is cleaning.
const CLEANING: Duration = Duration::from_secs(3);
/// What OMP keeps with its process state although it should last: its
/// memories and the key of the placeholders its transcripts can contain.
const MEMORIES: &str = "memories";
const PLACEHOLDER_KEY: &str = "secret-placeholder.key";
/// Locked while a process copies them from or to the drive.
const MEMORIES_LOCK: &str = "memories.lock";
/// Copies that are not in their place yet.
const INCOMING: &str = "incoming";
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
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        builder
    };
    #[cfg(not(unix))]
    let builder = fs::DirBuilder::new();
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
fn missing() -> RuntimeError {
    error(
        "resume_unavailable",
        "The saved OMP conversation is not on the drive",
    )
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
        lock(&folder).is_ok_and(|lock| self.delete(&folder, Some(lock)))
    }
    /// Copy the conversation `from` names, as it was at `digest`, for the one
    /// `to` will name, and return the id and the digest the copy has. It has
    /// its own copy of the outputs OMP saved, so either can be deleted.
    pub fn fork(
        &self,
        from: &str,
        digest: &str,
        to: &str,
    ) -> Result<(String, String), RuntimeError> {
        let source = self.conversation(from).ok_or_else(missing)?;
        let target = self.conversation(to).ok_or_else(missing)?;
        if source == target || !source.join(CONVERSATION).is_file() {
            return Err(missing());
        }
        let held = lock_soon(&source)?;
        if held.metadata().map_err(unavailable)?.len() > 0 {
            // It is cleaned when it is opened the next time.
            return Err(error(
                "resume_unavailable",
                "The saved OMP conversation was not closed properly",
            ));
        }
        let lock = lock_soon(&target)?;
        let copied = (|| {
            empty(&target).map_err(unavailable)?;
            for file in files(&source).map_err(unavailable)? {
                let name = file.strip_prefix(&source).unwrap_or(&file);
                let staged = name.extension().is_some_and(|kind| kind == "new");
                if !staged && name != Path::new(LOCK) && name != Path::new(CONVERSATION) {
                    copy(&file, &target.join(name)).map_err(unavailable)?;
                }
            }
            let file = target.join(CONVERSATION);
            let id = cwd::fork(&source.join(CONVERSATION), digest, &file)?;
            Ok((id, cwd::digest(&file)?))
        })();
        if copied.is_err() {
            self.delete(&target, Some(lock));
        }
        copied
    }
    /// Delete the folder of a conversation this process holds the `lock` of,
    /// and the images only it uses, which OMP keeps in one place for all
    /// conversations.
    fn delete(&self, conversation: &Path, lock: Option<fs::File>) -> bool {
        let images = self.images();
        let mine = named(conversation, &images).unwrap_or_default();
        // Nobody opens it before it is gone. A drive that keeps a folder as
        // long as a file in it is open needs the lock to go first.
        let gone = fs::remove_dir_all(conversation).is_ok();
        drop(lock);
        if !gone && fs::remove_dir_all(conversation).is_err() {
            return false;
        }
        if !mine.is_empty()
            && let Ok(shared) = named(&self.sessions(), &mine)
        {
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
            if !clean(&folder, secrets) || lock.set_len(0).is_err() {
                self.delete(&folder, Some(lock));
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
    /// Have the memories for this process alone as long as the lock lives,
    /// and a place for what comes to them, where nothing is yet.
    fn memories(&self) -> io::Result<(fs::File, PathBuf)> {
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.root.join(MEMORIES_LOCK))?;
        fs2::FileExt::lock_exclusive(&lock)?;
        // A crash or a pulled drive can have left some.
        let incoming = self.root.join(INCOMING);
        remove(&incoming)?;
        Ok((lock, incoming))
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
fn named(
    folder: &Path,
    images: &BTreeMap<String, PathBuf>,
) -> io::Result<BTreeMap<String, PathBuf>> {
    let mut found = BTreeMap::new();
    if images.is_empty() {
        return Ok(found);
    }
    for file in files(folder)? {
        if file.extension().is_none_or(|kind| kind != "jsonl") {
            continue;
        }
        let text = fs::read(&file)?;
        let text = String::from_utf8_lossy(&text);
        for (at, _) in text.match_indices("blob:sha256:") {
            let name = text.get(at + 12..at + 76).unwrap_or_default();
            if let Some(path) = images.get(name) {
                found.insert(name.to_owned(), path.clone());
            }
        }
    }
    Ok(found)
}
/// Every file below `folder`, none when it is missing. Links are neither
/// listed nor followed.
pub(super) fn files(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = vec![];
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        let entries = match fs::read_dir(folder) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            entries => entries?,
        };
        for entry in entries {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file() {
                found.push(entry.path());
            }
        }
    }
    Ok(found)
}
/// Whether there is anything at `path`, which can be a link.
fn exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
/// Remove everything from the folder of a conversation but its lock.
fn empty(conversation: &Path) -> io::Result<()> {
    for entry in fs::read_dir(conversation)? {
        let entry = entry?;
        if entry.file_name() != LOCK {
            remove(&entry.path())?;
        }
    }
    Ok(())
}
/// Take `secrets` out of the files of a conversation this process holds, all
/// but its lock: Windows lets nobody read a locked file.
fn clean(conversation: &Path, secrets: &[Zeroizing<String>]) -> bool {
    files(conversation).is_ok_and(|mut files| {
        files.retain(|file| *file != conversation.join(LOCK));
        credentials::mask(&files, secrets)
    })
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
/// As [`lock`], but make the folder and wait for one that is only being
/// cleaned ([`Home::settle_abandoned`]) or deleted.
fn lock_soon(conversation: &Path) -> Result<fs::File, RuntimeError> {
    let until = Instant::now() + CLEANING;
    loop {
        folder(conversation)?;
        let locked = lock(conversation);
        let there = conversation.join(LOCK).is_file();
        let busy = locked.as_ref().is_err_and(|e| e.code == "runtime_busy");
        if (there && !busy) || Instant::now() >= until {
            return locked;
        }
        drop(locked);
        std::thread::sleep(Duration::from_millis(20));
    }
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
    /// It has messages, which OMP has to have too.
    pub continued: bool,
    lock: Option<fs::File>,
    /// OMP's process state in the launch's temporary folder, and the settings
    /// folder on the drive its lasting parts belong to.
    state: PathBuf,
    agent: PathBuf,
    /// Digests of the files brought there; `None` until all of them are.
    brought: Option<BTreeMap<PathBuf, String>>,
    /// What the process was given and must not leave in a file.
    pub secrets: Vec<Zeroizing<String>>,
    /// A daemon that was killed left the conversation as it is.
    abandoned: bool,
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
        let (path, saved) = match opening {
            Opening::New(None) => (Some(temporary.join("session")), false),
            Opening::New(Some(snapshot)) => (home.conversation(snapshot), false),
            Opening::Saved { snapshot, .. } => (home.conversation(snapshot), true),
        };
        let path = path.ok_or_else(missing)?;
        if saved && !path.join(CONVERSATION).is_file() {
            return Err(missing());
        }
        let lock = lock_soon(&path)?;
        let marked = lock.metadata().map_err(unavailable)?.len() > 0;
        lock.set_len(1).map_err(unavailable)?;
        let file = path.join(CONVERSATION);
        let id = match opening {
            Opening::New(_) => {
                // What an earlier start of the same run left.
                empty(&path).map_err(unavailable)?;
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
            continued: saved && cwd::has_messages(&file)?,
            file,
            id,
            lock: Some(lock),
            state,
            agent,
            brought: None,
            secrets: vec![],
            // A new conversation has nothing of the one before.
            abandoned: marked && saved,
            referenced: saved,
            closed: false,
        };
        // Memories are for a conversation that goes on.
        if !matches!(opening, Opening::New(None)) {
            session.bring().map_err(unavailable)?;
        }
        Ok(session)
    }
    /// Copy the lasting files of OMP's process state to where it looks for
    /// them. On Windows OMP uses the home for them.
    fn bring(&mut self) -> io::Result<()> {
        if cfg!(windows) {
            return Ok(());
        }
        let _lock = self.home.memories()?;
        let mut brought = BTreeMap::new();
        for file in kept(&self.agent)? {
            let content = copy(&self.agent.join(&file), &self.state.join(&file))?;
            brought.insert(file, content);
        }
        self.brought = Some(brought);
        Ok(())
    }
    /// Take back the files this process changed, all of them or none, but
    /// nothing of the `broken` databases. What it did not change is on the
    /// drive as another process may have left it.
    fn take_back(&self, broken: &[PathBuf]) -> io::Result<()> {
        let Some(brought) = self.brought.as_ref().filter(|_| self.state.is_dir()) else {
            return Ok(());
        };
        let whole = |file: &Path| {
            let database = database(file).unwrap_or_else(|| file.to_owned());
            !broken.contains(&database)
        };
        let mut changed = vec![];
        for file in kept(&self.state)? {
            let from = self.state.join(&file);
            if whole(&from) && brought.get(&file) != Some(&fingerprint(&from)?) {
                changed.push(file);
            }
        }
        let mut gone = vec![];
        for (file, content) in brought {
            let from = self.state.join(file);
            if whole(&from) && !exists(&from)? {
                gone.push((self.agent.join(file), content));
            }
        }
        if changed.is_empty() && gone.is_empty() {
            return Ok(());
        }
        let (_lock, incoming) = self.home.memories()?;
        // Conversations on the drive already have the first one.
        if exists(&self.agent.join(PLACEHOLDER_KEY))? {
            changed.retain(|file| file != Path::new(PLACEHOLDER_KEY));
        }
        let copied: io::Result<Vec<_>> = changed
            .iter()
            .enumerate()
            .map(|(at, file)| {
                let copied = incoming.join(at.to_string());
                copy(&self.state.join(file), &copied)?;
                // On the drive before the old one goes.
                fs::File::open(&copied)?.sync_all()?;
                Ok((copied, self.agent.join(file)))
            })
            .collect();
        if copied.is_err() {
            remove(&incoming)?;
        }
        let copied = copied?;
        for (old, content) in gone {
            // Not when another process wrote to it since.
            if !fingerprint(&old).is_ok_and(|now| now == *content) {
                continue;
            }
            fs::remove_file(&old)?;
            let folders = old.ancestors().skip(1);
            for folder in folders.take_while(|folder| !folder.ends_with(MEMORIES)) {
                // Only an empty one goes.
                if fs::remove_dir(folder).is_err() {
                    break;
                }
            }
        }
        for (copied, to) in copied {
            if let Some(folder) = to.parent() {
                fs::create_dir_all(folder)?;
            }
            fs::rename(copied, to)?;
        }
        remove(&incoming)
    }
    /// What identifies the conversation as it is now, wherever the drive is.
    pub fn digest(&self) -> Result<String, RuntimeError> {
        cwd::digest(&self.file)
    }
    /// Whether the conversation has messages. One that cannot be read counts as
    /// one that has, which OMP then has to open.
    pub fn has_messages(&self) -> bool {
        cwd::has_messages(&self.file).unwrap_or(true)
    }
    /// Whether the process can stay open although its turn is over: nothing it
    /// wrote has to be cleaned of a credential now.
    pub fn clean(&self) -> bool {
        let free = |folder: &Path| {
            files(folder).is_ok_and(|mut files| {
                files.retain(|file| *file != self.folder.join(LOCK));
                credentials::free_of(&files, &self.secrets)
            })
        };
        free(&self.folder)
            && free(&self.state)
            && (!cfg!(windows) || free(&self.agent.join(MEMORIES)))
            && credentials::vacant(&self.agent.join("agent.db"))
    }
    /// Settle what the ended process leaves on the drive: its memories come
    /// back, no file keeps a credential it was given, and a conversation
    /// nothing refers to is deleted. The conversation goes too when a
    /// credential cannot be taken out of it.
    pub fn close(&mut self) {
        if std::mem::replace(&mut self.closed, true) {
            return;
        }
        let clean = clean(&self.folder, &self.secrets);
        let broken = settle(&self.state.join(MEMORIES));
        let mask = |folder: &Path| {
            files(folder).is_ok_and(|files| credentials::mask(&files, &self.secrets))
        };
        if mask(&self.state) {
            // Without the drive there is nowhere to take them.
            let _ = self.take_back(&broken);
        }
        if cfg!(windows) {
            // OMP has its memories and logs in the home there.
            mask(&self.agent.join(MEMORIES));
            mask(&self.agent.with_file_name("logs"));
        }
        credentials::clear(&self.agent.join("agent.db"));
        let lock = self.lock.take();
        if !clean || !self.referenced {
            // Nothing will continue it.
            self.home.delete(&self.folder, lock);
        } else if let Some(lock) = lock
            && !(self.abandoned && self.secrets.is_empty())
        {
            // One that was abandoned stays marked until a process that has a
            // credential to look for could clean it.
            let _ = lock.set_len(0);
        }
        self.home.settle_abandoned(&self.secrets);
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}
/// The files below `folder`, OMP's process state, that last. The paths start
/// there.
fn kept(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = files(&folder.join(MEMORIES))?;
    let key = folder.join(PLACEHOLDER_KEY);
    if key.is_file() {
        found.push(key);
    }
    let found = found
        .iter()
        .filter_map(|file| file.strip_prefix(folder).ok());
    Ok(found.map(Path::to_owned).collect())
}
/// Write what is in a file to `out` and return its digest.
fn read(file: &Path, out: &mut impl Write) -> io::Result<String> {
    let mut file = fs::File::open(file)?;
    let mut content = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match file.read(&mut buffer)? {
            0 => return Ok(format!("{:x}", content.finalize())),
            read => {
                content.update(&buffer[..read]);
                out.write_all(&buffer[..read])?;
            }
        }
    }
}
fn fingerprint(file: &Path) -> io::Result<String> {
    read(file, &mut io::sink())
}
/// Make a copy of a file only its owner can read, and return its digest.
fn copy(from: &Path, to: &Path) -> io::Result<String> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    read(from, &mut options.open(to)?)
}
fn remove(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(kind) if kind.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(_) => Ok(()),
    }
}
/// What SQLite puts beside a database while a process has it open.
const BESIDE: [&str; 3] = ["-wal", "-journal", "-shm"];
/// The database `file` is beside.
fn database(file: &Path) -> Option<PathBuf> {
    let name = file.to_str()?;
    BESIDE
        .iter()
        .find_map(|end| name.strip_suffix(end))
        .map(PathBuf::from)
}
/// Have each database below `folder` in one file again, and return those that
/// are broken. A process that was stopped leaves its last changes beside it.
fn settle(folder: &Path) -> Vec<PathBuf> {
    let files = files(folder).unwrap_or_default();
    let mut open: Vec<_> = files.iter().filter_map(|file| database(file)).collect();
    open.sort();
    open.dedup();
    open.retain(|database| database.is_file() && !credentials::settle(database));
    open
}

/// On Windows OMP has its memories on the drive.
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    /// A drive and the temporary folders of two launches.
    struct Fixture {
        root: tempfile::TempDir,
        home: Home,
        settings: String,
    }
    fn fixture(memories: &[(&str, &str)]) -> Fixture {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("runtimes")).unwrap();
        let home = Home::of(root.path(), "omp");
        home.prepare().unwrap();
        let settings = home.settings_folder().unwrap();
        let fixture = Fixture {
            root,
            home,
            settings,
        };
        for (name, text) in memories {
            write(&fixture.kept(), name, text);
        }
        fixture
    }
    fn write(folder: &Path, name: &str, text: &str) {
        let file = folder.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    impl Fixture {
        /// OMP's state on the drive.
        fn kept(&self) -> PathBuf {
            self.home.path().join(&self.settings).join("agent")
        }
        fn open(&self, launch: &str) -> Result<Session, RuntimeError> {
            self.start(launch, &Opening::New(Some(&snapshot(launch))))
        }
        fn start(&self, launch: &str, opening: &Opening) -> Result<Session, RuntimeError> {
            let temporary = self.root.path().join(launch);
            fs::create_dir_all(&temporary).unwrap();
            Session::open(
                self.home.clone(),
                &self.settings,
                &temporary,
                "/work",
                opening,
            )
        }
        /// The memories on the drive, by name.
        fn memories(&self) -> BTreeMap<String, String> {
            let kept = kept(&self.kept()).unwrap().into_iter();
            kept.map(|file| {
                let text = fs::read(self.kept().join(&file)).unwrap();
                (
                    file.to_string_lossy().into_owned(),
                    String::from_utf8_lossy(&text).into_owned(),
                )
            })
            .collect()
        }
    }
    /// The name of the conversation of one launch.
    fn snapshot(launch: &str) -> String {
        format!("omp-{}.sealed", &digest(launch.as_bytes())[..32])
    }
    fn expected(memories: &[(&str, &str)]) -> BTreeMap<String, String> {
        let memories = memories.iter();
        memories
            .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
            .collect()
    }
    const NOTES: [(&str, &str); 4] = [
        ("memories/project/MEMORY.md", "what was learned"),
        ("memories/project/notes/a.md", "a"),
        ("memories/project/notes/b.md", "b"),
        ("secret-placeholder.key", "first"),
    ];
    #[test]
    fn a_start_that_fails_leaves_the_memories_on_the_drive_alone() {
        let drive = fixture(&NOTES);
        for blocked in ["MEMORY.md", "notes/a.md", "notes/b.md"] {
            // A folder is in the place of one of the copies.
            let place = drive.root.path().join(blocked.replace('/', "-"));
            let place = place.join("state/omp/memories/project").join(blocked);
            fs::create_dir_all(place).unwrap();
            let error = drive.open(&blocked.replace('/', "-")).err().unwrap();
            assert_eq!(error.code, "state_unavailable");
            assert_eq!(drive.memories(), expected(&NOTES), "{blocked}");
        }
    }
    #[test]
    fn two_processes_at_a_time_keep_what_the_other_one_learned() {
        let drive = fixture(&NOTES);
        let first = drive.open("first").unwrap();
        let second = drive.open("second").unwrap();
        let project = "memories/project";
        write(&first.state, &format!("{project}/first.md"), "1");
        write(&first.state, &format!("{project}/notes/a.md"), "a, says 1");
        write(
            &first.state,
            &format!("{project}/MEMORY.md"),
            "learned by 1",
        );
        fs::remove_file(first.state.join(project).join("notes/b.md")).unwrap();
        write(&second.state, &format!("{project}/second.md"), "2");
        write(
            &second.state,
            &format!("{project}/MEMORY.md"),
            "learned by 2",
        );
        // The first one changed it, so it does not go with the second one's.
        fs::remove_file(second.state.join(project).join("notes/a.md")).unwrap();
        drop(first);
        drop(second);
        let after = [
            ("memories/project/MEMORY.md", "learned by 2"),
            ("memories/project/first.md", "1"),
            ("memories/project/notes/a.md", "a, says 1"),
            ("memories/project/second.md", "2"),
            ("secret-placeholder.key", "first"),
        ];
        assert_eq!(drive.memories(), expected(&after));
        // All of a project's memories can go too, and nothing else is left.
        let last = drive.open("last").unwrap();
        fs::remove_dir_all(last.state.join("memories")).unwrap();
        drop(last);
        assert_eq!(drive.memories(), expected(&after[4..]));
        let left = fs::read_dir(drive.kept().join("memories")).unwrap();
        assert_eq!(left.count(), 0);
        assert!(!drive.home.root.join(INCOMING).exists());
    }
    /// A folder that is gone is no process that forgot everything.
    #[test]
    fn a_temporary_folder_that_is_gone_takes_no_memories_with_it() {
        let drive = fixture(&NOTES);
        let session = drive.open("first").unwrap();
        fs::remove_dir_all(&session.state).unwrap();
        drop(session);
        assert_eq!(drive.memories(), expected(&NOTES));
    }
    #[test]
    fn the_key_of_the_first_transcripts_stays() {
        let drive = fixture(&NOTES[..3]);
        let (first, second) = (drive.open("first").unwrap(), drive.open("second").unwrap());
        write(&first.state, PLACEHOLDER_KEY, "first");
        write(&second.state, PLACEHOLDER_KEY, "second");
        drop(first);
        drop(second);
        assert_eq!(drive.memories(), expected(&NOTES));
    }
    /// OMP is stopped with its database open.
    #[test]
    fn a_database_comes_back_in_one_file_with_its_last_changes() {
        let drive = fixture(&[]);
        let stopped = |launch: &str, sql: &str| {
            let session = drive.open(launch).unwrap();
            let open = drive.root.path().join(launch).join("open");
            copy_all(&session.state, &open);
            let database = open.join("memories/store/store.db");
            fs::create_dir_all(database.parent().unwrap()).unwrap();
            let database = rusqlite::Connection::open(database).unwrap();
            database.execute_batch(sql).unwrap();
            // As the files are while it is open.
            copy_all(&open, &session.state);
            assert!(session.state.join("memories/store/store.db-wal").is_file());
        };
        stopped(
            "first",
            "PRAGMA journal_mode = WAL; CREATE TABLE notes (text TEXT);
             INSERT INTO notes VALUES ('one')",
        );
        stopped("second", "INSERT INTO notes VALUES ('two')");
        let names: Vec<_> = drive.memories().into_keys().collect();
        assert_eq!(names, ["memories/store/store.db"]);
        let database = drive.kept().join(&names[0]);
        let database = rusqlite::Connection::open(database).unwrap();
        let count = "SELECT count(*) FROM notes";
        let count: i64 = database.query_row(count, [], |row| row.get(0)).unwrap();
        assert_eq!(count, 2);
    }
    #[test]
    fn a_database_that_is_broken_does_not_replace_the_one_on_the_drive() {
        let store = [("memories/store/store.db", "the last good one")];
        let drive = fixture(&store);
        let session = drive.open("first").unwrap();
        write(&session.state, store[0].0, &"no database ".repeat(1000));
        write(&session.state, "memories/store/store.db-wal", "and changes");
        write(&session.state, "memories/project/MEMORY.md", "learned");
        drop(session);
        let expected = expected(&[store[0], ("memories/project/MEMORY.md", "learned")]);
        assert_eq!(drive.memories(), expected);
    }
    #[test]
    fn a_launch_without_a_conversation_leaves_the_memories_out() {
        let drive = fixture(&NOTES);
        let session = drive.start("models", &Opening::New(None)).unwrap();
        assert!(files(&session.state).unwrap().is_empty());
        write(&session.state, "memories/project/MEMORY.md", "nobody asked");
        drop(session);
        assert_eq!(drive.memories(), expected(&NOTES));
    }
    /// A daemon was killed while a process with a credential had it open.
    #[test]
    fn an_abandoned_conversation_stays_marked_until_it_is_cleaned() {
        const KEY: &str = "a key of the last process";
        let drive = fixture(&[]);
        let snapshot = snapshot("talk");
        let mut first = drive.open("talk").unwrap();
        first.referenced = true;
        let (folder, digest) = (first.folder.clone(), first.digest().unwrap());
        drop(first);
        let marked = || fs::metadata(folder.join(LOCK)).unwrap().len() > 0;
        assert!(!marked());
        fs::write(folder.join(LOCK), "x").unwrap();
        write(&folder, "output.txt", KEY);
        let again = Opening::Saved {
            snapshot: &snapshot,
            digest: &digest,
            keep_later: true,
        };
        // A start that failed before it had the credential.
        drop(drive.start("failed", &again).unwrap());
        assert!(marked());
        let mut session = drive.start("works", &again).unwrap();
        session.secrets = vec![Zeroizing::new(KEY.into())];
        drop(session);
        assert!(!marked());
        let output = fs::read_to_string(folder.join("output.txt")).unwrap();
        assert!(!output.contains(KEY), "{output}");
        // One that had nothing to clean leaves no mark.
        drop(drive.start("later", &again).unwrap());
        assert!(!marked());
    }
    #[test]
    fn a_conversation_that_is_being_cleaned_opens_a_moment_later() {
        let drive = fixture(&[]);
        let held = drive.open("talk").unwrap();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(200));
                drop(held);
            });
            drive.open("talk").unwrap();
        });
        let _held = drive.open("talk").unwrap();
        let busy = drive.open("talk").err().unwrap();
        assert_eq!(busy.code, "runtime_busy");
    }
    fn copy_all(from: &Path, to: &Path) {
        for file in files(from).unwrap() {
            let to = to.join(file.strip_prefix(from).unwrap());
            remove(&to).unwrap();
            copy(&file, &to).unwrap();
        }
    }
}
