//! Daemon lifecycle: compose services, publish the endpoint, serve until a
//! stop request or drive removal, then close connections and remove the
//! endpoint. Also launches a detached daemon, stops one, and recovers stale
//! endpoints without touching other drive data.

mod detach;
mod drive_lock;
mod presence;

use crate::{
    client::{Client, ClientError},
    endpoint::{self, Capability, Endpoint, EndpointError},
    methods::{
        self,
        daemon::{DaemonStatus, STATUS, STOP},
    },
    router::{ClientInfo, Router, RouterError},
    rpc::CONTRACT_VERSION,
    services::{Services, ServicesError},
    transport::{Server, TransportConfig},
};
use aidex_core::ServiceErrorCode;
use aidex_drive::DrivePaths;
use aidex_events::{DaemonStopReason, EventKind, EventLog, EventScope};
use aidex_terminal::End;
use drive_lock::DriveLock;
use serde_json::Value;
use std::{
    env, fmt, io,
    net::{SocketAddr, TcpStream},
    path::{self, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// How long `launch` waits for a spawned daemon to answer `daemon.status`:
/// generous, for a slow drive or a loaded host. A daemon that exits during
/// startup is reported at once.
pub const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
/// How long `stop` waits for the daemon to remove its endpoint, and `launch` for a
/// previous daemon that is still stopping.
pub const STOP_TIMEOUT: Duration = Duration::from_secs(15);
const PROBE_TIMEOUT: Duration = Duration::from_millis(250);
/// How long a daemon waits for the drive's instance lock: enough for one whose
/// endpoint is already gone to exit, or for a launcher's brief probe.
const LOCK_PATIENCE: Duration = Duration::from_secs(2);

fn lifecycle_client() -> ClientInfo {
    ClientInfo::new("aidexd-lifecycle", env!("CARGO_PKG_VERSION"))
}

/// Cooperative stop request shared by the listener and `daemon.stop`.
#[derive(Clone, Debug, Default)]
pub struct ShutdownSignal(Arc<AtomicBool>);

impl ShutdownSignal {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn request(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_requested(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Reports whether the selected drive is still present.
pub type DriveProbe = Arc<dyn Fn(&Path) -> bool + Send + Sync>;

#[derive(Clone)]
pub struct DaemonOptions {
    pub transport: TransportConfig,
    /// Listener poll interval for stop requests and drive presence.
    pub poll_interval: Duration,
    /// A `false` result stops the daemon. `None` checks that the drive the
    /// daemon started on is still at its path, with its manifest.
    pub drive_present: Option<DriveProbe>,
    /// Updater trust store and self-test; `None` uses the built-in trust store and
    /// the process self-test (tests inject run-time keys here).
    pub updater: Option<aidex_updater::UpdaterConfig>,
}

impl Default for DaemonOptions {
    fn default() -> Self {
        Self {
            transport: TransportConfig::default(),
            poll_interval: Duration::from_millis(50),
            drive_present: None,
            updater: None,
        }
    }
}

impl fmt::Debug for DaemonOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DaemonOptions")
            .field("transport", &self.transport)
            .field("poll_interval", &self.poll_interval)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// `daemon.stop` or [`DaemonHandle::stop`].
    Requested,
    /// The selected drive disappeared.
    DriveRemoved,
}

/// Endpoint recovery outcome before a start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery {
    NoEndpoint,
    RemovedStale,
}

#[derive(Debug)]
pub enum DaemonError {
    DriveUnavailable(PathBuf),
    AlreadyRunning {
        pid: u32,
    },
    /// Something answers on the endpoint's port but cannot be authenticated.
    EndpointBusy(String),
    Endpoint(EndpointError),
    Services(ServicesError),
    Router(RouterError),
    Client(ClientError),
    Io {
        context: &'static str,
        source: io::Error,
    },
    Launch(String),
    NotReady(String),
    StopTimeout(Duration),
}

impl DaemonError {
    pub fn code(&self) -> ServiceErrorCode {
        match self {
            Self::DriveUnavailable(_)
            | Self::Io { .. }
            | Self::Launch(_)
            | Self::NotReady(_)
            | Self::StopTimeout(_) => ServiceErrorCode::Unavailable,
            Self::AlreadyRunning { .. } | Self::EndpointBusy(_) => ServiceErrorCode::Conflict,
            Self::Endpoint(error) => error.code(),
            Self::Services(error) => error.code(),
            Self::Router(_) => ServiceErrorCode::Internal,
            Self::Client(error) => error.code(),
        }
    }
}

impl fmt::Display for DaemonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DriveUnavailable(root) => {
                write!(f, "selected drive is unavailable: {}", root.display())
            }
            Self::AlreadyRunning { pid } => write!(f, "daemon is already running (pid {pid})"),
            Self::EndpointBusy(message) | Self::Launch(message) | Self::NotReady(message) => {
                f.write_str(message)
            }
            Self::Endpoint(error) => error.fmt(f),
            Self::Services(error) => error.fmt(f),
            Self::Router(error) => write!(f, "invalid method registration: {error}"),
            Self::Client(error) => error.fmt(f),
            Self::Io { context, source } => write!(f, "{context}: {source}"),
            Self::StopTimeout(timeout) => write!(
                f,
                "daemon acknowledged stop but did not exit within {} s",
                timeout.as_secs()
            ),
        }
    }
}

impl std::error::Error for DaemonError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Endpoint(error) => Some(error),
            Self::Services(error) => Some(error),
            Self::Router(error) => Some(error),
            Self::Client(error) => Some(error),
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// A composed daemon that has not started listening yet.
pub struct Daemon {
    root: PathBuf,
    services: Arc<Services>,
    router: Router,
    options: DaemonOptions,
    shutdown: ShutdownSignal,
    drive_present: DriveProbe,
    /// Released last, after the services.
    lock: DriveLock,
}

impl Daemon {
    pub fn new(root: &Path) -> Result<Self, DaemonError> {
        Self::with_options(root, DaemonOptions::default())
    }

    /// Claim the drive, open services on `root`, and register every built-in and
    /// domain method. A drive another daemon holds is refused before any of its
    /// stores is opened, because opening them recovers from a crash.
    pub fn with_options(root: &Path, options: DaemonOptions) -> Result<Self, DaemonError> {
        if !root.is_dir() {
            return Err(DaemonError::DriveUnavailable(root.to_path_buf()));
        }
        // An uninitialized folder is refused before the lock creates anything in it.
        DrivePaths::open(root).map_err(|error| {
            DaemonError::Services(ServicesError::new("drive", error.code(), error.to_string()))
        })?;
        // Taken before the services open, so a drive swapped meanwhile is noticed.
        let drive_present = match &options.drive_present {
            Some(probe) => Arc::clone(probe),
            None => presence::probe(root)
                .map_err(|_| DaemonError::DriveUnavailable(root.to_path_buf()))?,
        };
        let lock = claim_drive(root)?;
        let shutdown = ShutdownSignal::new();
        let services = Arc::new(
            Services::open_with(root, shutdown.clone(), options.updater.clone())
                .map_err(DaemonError::Services)?,
        );
        let mut router = Router::new();
        methods::register_all(&mut router, &services).map_err(DaemonError::Router)?;
        Ok(Self {
            root: root.to_path_buf(),
            services,
            router,
            options,
            shutdown,
            drive_present,
            lock,
        })
    }

    pub fn services(&self) -> &Arc<Services> {
        &self.services
    }

    /// Extra registrations, e.g. test-only methods.
    pub fn router_mut(&mut self) -> &mut Router {
        &mut self.router
    }

    /// Bind loopback, publish the endpoint (failing if one exists), and serve
    /// on a background thread.
    pub fn start(self) -> Result<DaemonHandle, DaemonError> {
        let token = Capability::generate().map_err(DaemonError::Endpoint)?;
        let server = Server::bind(
            self.router,
            token.clone(),
            self.options.transport.clone(),
            self.shutdown.clone(),
        )
        .map_err(|source| DaemonError::Io {
            context: "cannot bind daemon endpoint",
            source,
        })?;
        let port = server.port().map_err(|source| DaemonError::Io {
            context: "cannot read daemon endpoint port",
            source,
        })?;
        let endpoint = Endpoint {
            version: CONTRACT_VERSION,
            pid: self.services.pid(),
            port,
            token,
        };
        let published = endpoint::publish(&self.root, &endpoint).map_err(DaemonError::Endpoint)?;
        // This daemon now owns the drive: finish or roll back an interrupted update
        // before serving (outcome and failures are events and `update.status`).
        self.services.recover_updates();
        // Likewise, no tool of an earlier daemon owns its scratch folders now.
        // There may be a lot to delete, so requests are served meanwhile.
        let sweep = self.services.native().sweep_scratch();
        let events = self.services.events().clone();
        let started = EventKind::DaemonStarted {
            pid: self.services.pid(),
            version: env!("CARGO_PKG_VERSION").into(),
        };
        if let Err(error) = events.append(EventScope::global(), started) {
            let _ = published.remove();
            return Err(DaemonError::Services(ServicesError::new(
                "events",
                error.code(),
                error.to_string(),
            )));
        }
        let broker = Arc::clone(self.services.broker());
        let native = self.services.native().clone();
        let inference = self.services.inference().clone();
        let runtime = self.services.runtime().ok().cloned();
        let terminals = self.services.domains().terminal.terminals().clone();
        drop(self.services);
        let root = self.root.clone();
        let options = self.options;
        let drive_present = self.drive_present;
        let own = published.clone();
        let thread = thread::Builder::new()
            .name("aidexd-accept".into())
            .spawn(move || {
                // The saved model is verified and loaded on its own worker;
                // accepting IPC never waits for GGUF hashing or llama.cpp readiness.
                let _ = inference.restore_saved();
                let outcome = server.run(&root, options.poll_interval, &drive_present, |outcome| {
                    drop(sweep);
                    let drive_removed = matches!(outcome, Ok(StopReason::DriveRemoved));
                    let terminals = terminals.shut_down(match drive_removed {
                        true => End::Kill,
                        false => End::Hangup,
                    });
                    native.shutdown();
                    // Official logins end and no vendor process outlives
                    // the daemon; nothing starts on this manager afterwards.
                    if let Some(runtime) = &runtime {
                        let _ = runtime.shutdown();
                    }
                    let _ = inference.shutdown();
                    record_stopping(&events, outcome);
                    // No tool process outlives the daemon (or the drive).
                    broker.shutdown_processes(drive_removed);
                    if terminals.wait().failed > 0 {
                        eprintln!(
                            "aidexd: a stop could not confirm that every program in a terminal ended"
                        );
                    }
                });
                let _ = inference.shutdown();
                let cleanup = own.remove();
                match (outcome, cleanup) {
                    (Ok(reason), Ok(())) => Ok(reason),
                    // A removed drive cannot be cleaned; recovery handles the leftover file.
                    (Ok(StopReason::DriveRemoved), Err(_)) => Ok(StopReason::DriveRemoved),
                    (Ok(_), Err(error)) => Err(DaemonError::Endpoint(error)),
                    (Err(source), _) => Err(DaemonError::Io {
                        context: "daemon listener failed",
                        source,
                    }),
                }
            });
        match thread {
            Ok(thread) => Ok(DaemonHandle {
                endpoint,
                root: self.root,
                shutdown: self.shutdown,
                thread: Some(thread),
                _lock: self.lock,
            }),
            Err(source) => {
                let _ = published.remove();
                Err(DaemonError::Io {
                    context: "cannot start daemon listener thread",
                    source,
                })
            }
        }
    }
}

/// Take the drive's instance lock, or fail if a daemon has published an endpoint
/// (even a stale one, which only `launch` recovers) or holds the lock.
fn claim_drive(root: &Path) -> Result<DriveLock, DaemonError> {
    let deadline = Instant::now() + LOCK_PATIENCE;
    loop {
        let lock = DriveLock::try_acquire(root).map_err(|error| {
            DaemonError::Services(ServicesError::new(
                "daemon",
                error.code(),
                error.to_string(),
            ))
        })?;
        let endpoint = endpoint::state_path(root);
        if endpoint.exists() {
            return Err(DaemonError::Endpoint(EndpointError::Exists(endpoint)));
        }
        match lock {
            Some(lock) => return Ok(lock),
            None if Instant::now() >= deadline => return Err(drive_held(root)),
            None => thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn drive_held(root: &Path) -> DaemonError {
    DaemonError::EndpointBusy(format!(
        "another daemon is starting or stopping on {}; retry in a few seconds",
        root.display()
    ))
}

/// Record `daemon.stopping` before connections close, so live subscribers may still
/// see it. Best effort: a removed drive cannot record anything.
fn record_stopping(events: &EventLog, outcome: &io::Result<StopReason>) {
    let reason = match outcome {
        Ok(StopReason::DriveRemoved) => DaemonStopReason::DriveRemoved,
        Ok(StopReason::Requested) | Err(_) => DaemonStopReason::Requested,
    };
    let _ = events.append(EventScope::global(), EventKind::DaemonStopping { reason });
}

/// A running daemon. Dropping it requests shutdown and waits for it.
pub struct DaemonHandle {
    endpoint: Endpoint,
    root: PathBuf,
    shutdown: ShutdownSignal,
    thread: Option<JoinHandle<Result<StopReason, DaemonError>>>,
    /// Released after the thread, and with it the daemon's services, has ended.
    _lock: DriveLock,
}

impl DaemonHandle {
    /// The published endpoint, including its capability (keep it in memory only).
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    pub fn drive_root(&self) -> &Path {
        &self.root
    }

    pub fn shutdown_signal(&self) -> &ShutdownSignal {
        &self.shutdown
    }

    /// Request a graceful stop; [`Self::wait`] for completion.
    pub fn stop(&self) {
        self.shutdown.request();
    }

    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    pub fn wait(mut self) -> Result<StopReason, DaemonError> {
        match self.thread.take() {
            Some(thread) => thread.join().unwrap_or_else(|_| {
                Err(DaemonError::Launch(
                    "daemon listener thread panicked".into(),
                ))
            }),
            None => Ok(StopReason::Requested),
        }
    }
}

impl Drop for DaemonHandle {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.shutdown.request();
            let _ = thread.join();
        }
    }
}

impl fmt::Debug for DaemonHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DaemonHandle")
            .field("endpoint", &self.endpoint)
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

/// The folder of the running program.
fn own_folder() -> io::Result<PathBuf> {
    let program = env::current_exe()?;
    let folder = program.parent().map(Path::to_path_buf);
    folder.ok_or_else(|| io::Error::other("the program is in no folder"))
}

/// Serve in the foreground (the `aidexd run` entry point). The process works in the folder
/// of its executable from then on, so nothing depends on the folder it was started from.
pub fn serve(root: &Path) -> Result<StopReason, DaemonError> {
    let root = path::absolute(root)
        .and_then(|root| env::set_current_dir(own_folder()?).map(|()| root))
        .map_err(|source| DaemonError::Io {
            context: "cannot enter the folder of the daemon",
            source,
        })?;
    let handle = Daemon::new(&root)?.start()?;
    println!("ready");
    handle.wait()
}

/// Refuse a live, stopping, or unverifiable endpoint and a drive whose instance
/// lock is held; remove only an endpoint proven unreachable. An endpoint whose daemon is stopping is reported once that daemon
/// closes its port.
pub fn recover_stale_endpoint(root: &Path) -> Result<Recovery, DaemonError> {
    recover(root).map_err(|refusal| refusal.error)
}

/// Why an endpoint was not recovered.
struct Refusal {
    error: DaemonError,
    /// Its daemon is starting or stopping, so trying again soon may succeed.
    transient: bool,
}

impl From<DaemonError> for Refusal {
    fn from(error: DaemonError) -> Self {
        Self {
            error,
            transient: false,
        }
    }
}

fn recover(root: &Path) -> Result<Recovery, Refusal> {
    let Some(summary) = endpoint::summarize(root).map_err(|error| {
        DaemonError::EndpointBusy(format!(
            "cannot safely recover daemon endpoint {}: {error}; delete it only if no daemon is running",
            endpoint::state_path(root).display()
        ))
    })?
    else {
        if DriveLock::is_held(root) {
            return Err(Refusal {
                error: drive_held(root),
                transient: true,
            });
        }
        return Ok(Recovery::NoEndpoint);
    };
    if let Some(port) = summary.port.filter(|port| *port != 0) {
        let address = SocketAddr::from(([127, 0, 0, 1], port));
        if TcpStream::connect_timeout(&address, PROBE_TIMEOUT).is_ok() {
            if summary.version == CONTRACT_VERSION {
                let peer = endpoint::read(root)
                    .ok()
                    .map(|endpoint| (endpoint.pid, handshake(&endpoint)));
                match peer {
                    Some((pid, Handshake::Accepted)) => {
                        return Err(DaemonError::AlreadyRunning { pid }.into());
                    }
                    Some((pid, Handshake::Unanswered)) => {
                        return Err(Refusal {
                            error: DaemonError::EndpointBusy(format!(
                                "daemon endpoint {} is in use: its daemon (pid {pid}) is still \
                                 stopping or does not answer; retry in a few seconds",
                                endpoint::state_path(root).display()
                            )),
                            transient: true,
                        });
                    }
                    Some((_, Handshake::Refused)) | None => {}
                }
            }
            let detail = if summary.version == CONTRACT_VERSION {
                "it is responding but did not accept this user's capability".to_owned()
            } else {
                format!(
                    "an IPC contract-v{} daemon appears to be running; stop it with the CLI that started it",
                    summary.version
                )
            };
            return Err(DaemonError::EndpointBusy(format!(
                "daemon endpoint {} is in use: {detail}",
                endpoint::state_path(root).display()
            ))
            .into());
        }
    }
    // Under the lock, so that no daemon can be publishing or still closing.
    let Some(_lock) = DriveLock::try_acquire(root).map_err(DaemonError::Endpoint)? else {
        return Err(Refusal {
            error: drive_held(root),
            transient: true,
        });
    };
    endpoint::remove(root).map_err(DaemonError::Endpoint)?;
    Ok(Recovery::RemovedStale)
}

/// How a reachable endpoint answered the handshake.
enum Handshake {
    Accepted,
    Refused,
    /// The connection closed or timed out without an answer: a stopping daemon
    /// keeps its port bound but accepts nobody.
    Unanswered,
}

fn handshake(endpoint: &Endpoint) -> Handshake {
    match Client::connect_endpoint(endpoint, lifecycle_client()) {
        Ok(_) => Handshake::Accepted,
        Err(ClientError::Unavailable(_)) => Handshake::Unanswered,
        Err(ClientError::Io(error)) if error.kind() == io::ErrorKind::TimedOut => {
            Handshake::Unanswered
        }
        Err(_) => Handshake::Refused,
    }
}

/// Recover a stale endpoint, first giving a daemon that is still starting or
/// stopping up to [`STOP_TIMEOUT`] to finish.
fn wait_for_drive(root: &Path) -> Result<(), DaemonError> {
    let deadline = Instant::now() + STOP_TIMEOUT;
    loop {
        match recover(root) {
            Ok(_) => return Ok(()),
            Err(refusal) if refusal.transient && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(refusal) => return Err(refusal.error),
        }
    }
}

/// Recover a stale endpoint (waiting for a daemon that is still stopping), spawn
/// `<executable> run --drive <root>` detached, and wait until it answers
/// `daemon.status`.
pub fn launch(root: &Path, executable: &Path) -> Result<DaemonStatus, DaemonError> {
    if !root.is_dir() {
        return Err(DaemonError::DriveUnavailable(root.to_path_buf()));
    }
    wait_for_drive(root)?;
    let mut spawned = detach::spawn(executable, root).map_err(|error| {
        DaemonError::Launch(format!("cannot launch `{}`: {error}", executable.display()))
    })?;
    let deadline = Instant::now() + STARTUP_TIMEOUT;
    let mut last_error = String::from("endpoint not published");
    loop {
        if let Some(status) = spawned.exited() {
            return Err(DaemonError::Launch(format!(
                "daemon exited during startup ({status}); run `aidexd run --drive {}` to see why",
                root.display()
            )));
        }
        if endpoint::state_path(root).is_file() {
            match Client::connect_with(root, lifecycle_client())
                .and_then(|mut client| client.call_as::<DaemonStatus>(STATUS, Value::Null))
            {
                Ok(status) => return Ok(status),
                Err(error) => last_error = error.to_string(),
            }
        }
        if Instant::now() >= deadline {
            spawned.kill();
            return Err(DaemonError::NotReady(format!(
                "daemon did not become ready within {} s ({last_error})",
                STARTUP_TIMEOUT.as_secs()
            )));
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// Ask the daemon to stop and wait until it removes its endpoint.
pub fn stop(root: &Path, timeout: Duration) -> Result<(), DaemonError> {
    let mut client = Client::connect_with(root, lifecycle_client()).map_err(DaemonError::Client)?;
    client
        .call(STOP, Value::Null)
        .map_err(DaemonError::Client)?;
    drop(client);
    let deadline = Instant::now() + timeout;
    while endpoint::state_path(root).exists() {
        if Instant::now() >= deadline {
            return Err(DaemonError::StopTimeout(timeout));
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}
