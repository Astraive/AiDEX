use crate::{
    Driver, RuntimeAuth, RuntimeConfig,
    binding::CredentialBinding,
    manager::Configs,
    omp, profiles,
    protocol::{Protocol, prompt, uuid},
    snapshot::Capture,
    state::{Lease, ProfileLease, ProfileUse, State, error},
    transport::{Idle, Transport},
};
use aidex_auth::AuthService;
use aidex_core::CancelToken;
use aidex_native_sessions::*;
use aidex_sandbox::{
    CommandSpec, KillReason, ManagedProcess, Mount, NetworkMode, ResourceLimits, Sandbox,
    SandboxLevel, SandboxRequest, StopReason,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError, Weak},
    time::{Duration, Instant, SystemTime},
};
use zeroize::Zeroizing;
pub(crate) type NetworkGate = Arc<dyn Fn() -> bool + Send + Sync>;
/// Launches paused for an approval decision, by run id.
type Parked = Mutex<BTreeMap<String, Live>>;
/// How long a launch of a managed account waits for another launch of it to
/// get past its credential refresh before it starts anyway.
const LEASE_WAIT: Duration = Duration::from_secs(30);
/// How often a running launch's watcher looks for a credential the vendor
/// refreshed.
const CREDENTIAL_POLL: Duration = Duration::from_millis(250);
/// How long a model-list probe may take, start included. The desktop waits for
/// it before its next call, so only OMP gets more: it needs well over ten
/// seconds to start from a slow drive or on a busy computer.
fn probe_limit(driver: Driver) -> Duration {
    Duration::from_secs(if driver == Driver::Omp { 45 } else { 15 })
}
/// The gate closed while a launch ran or waited.
const PAUSED: &str =
    "External runtimes were paused: offline mode, a locked vault or an emergency stop";
/// Ends a reply whose background work went silent and was stopped.
const STOPPED_WORK: &str =
    "Work was still running in the background. It sent nothing for too long, so AiDEX stopped it.";
/// A request that waits for a decision, with the frame that answers it either
/// way.
struct Pending {
    request_id: String,
    reference: Value,
    fingerprint: String,
    allow: Value,
    deny: Value,
}
/// What a resume reference binds: the native branch and its encrypted snapshot,
/// the account and auth configuration, and the credential the launch used.
/// Every field is value-free resume metadata that `aidex_events::redact_text`
/// leaves unchanged; the harness refuses a reference it would alter.
pub(crate) struct Evidence {
    snapshot: String,
    /// Digest of the last snapshot this launch saved; `None` while none of its
    /// snapshots can be resumed (the reference is then not resumable).
    snapshot_digest: Option<String>,
    /// Closed code of the last snapshot failure.
    snapshot_error: Option<&'static str>,
    run_id: String,
    session_id: String,
    account_revision: Option<String>,
    /// Digest of the driver, profile and auth configuration.
    config_digest: String,
    credential_binding: CredentialBinding,
    native_branch_id: String,
}
/// The managed account credential restored into one launch's home, kept in
/// step with the refreshes the vendor makes there. The vendor rotates the
/// refresh token, so a refresh is saved as soon as it is seen, and only over
/// the credential this launch started from: a newer one that another launch
/// of the same account saved meanwhile is never overwritten.
struct CredentialSync {
    state: Arc<State>,
    profile: String,
    revision: Option<String>,
    home: PathBuf,
    progress: Mutex<Progress>,
    _use: ProfileUse,
}
struct Progress {
    /// Digest of the credential the stored profile held when this launch
    /// restored or last saved it.
    saved: String,
    /// Digest of the credential last read from the home.
    seen: String,
    /// Length and modification time of that read, to skip an unchanged file.
    stamp: Option<(u64, Option<SystemTime>)>,
    /// Another launch saved a newer credential, or the account changed or
    /// signed out: this launch saves nothing more.
    superseded: bool,
    /// A credential the transport does not scrub yet appeared in the home.
    fresh: bool,
    /// Held until this launch is past the point where the vendor refreshes a
    /// stale credential (see [`ProfileLease`]).
    lease: Option<ProfileLease>,
}
fn credential_stamp(home: &Path) -> Option<(u64, Option<SystemTime>)> {
    std::fs::symlink_metadata(home.join("auth.json"))
        .ok()
        .map(|m| (m.len(), m.modified().ok()))
}
impl CredentialSync {
    fn progress(&self) -> std::sync::MutexGuard<'_, Progress> {
        self.progress.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Save a credential the vendor refreshed. Best effort: a locked vault or
    /// a failed write is retried at the next look. Unless `thorough`, an
    /// `auth.json` whose length and modification time did not change since
    /// the last look is not read again (the watcher's frequent polls).
    fn sync(&self, thorough: bool) {
        let mut progress = self.progress();
        if progress.superseded {
            return;
        }
        let stamp = credential_stamp(&self.home);
        if !thorough
            && stamp.is_some()
            && stamp == progress.stamp
            && progress.seen == progress.saved
        {
            return;
        }
        let Ok(current) = profiles::credential_digest(&self.home) else {
            // Missing or mid-write: looked at again later.
            return;
        };
        progress.stamp = stamp;
        if current != progress.seen {
            progress.seen = current.clone();
            progress.fresh = true;
        }
        if current == progress.saved {
            return;
        }
        let Ok(_guard) = self.state.credential_guard() else {
            return;
        };
        match self.state.stored_credential_digest(&self.profile) {
            Ok(Some(stored)) if stored == progress.saved => {}
            // Another launch saved a newer credential, or the account was
            // signed out.
            Ok(_) => {
                progress.superseded = true;
                progress.lease = None;
                return;
            }
            Err(_) => return,
        }
        match profiles::persist_native_credentials(
            &self.state,
            &self.profile,
            &self.home,
            &self.revision,
        ) {
            Ok(()) => {
                progress.saved = self
                    .state
                    .stored_credential_digest(&self.profile)
                    .ok()
                    .flatten()
                    .unwrap_or(current);
                // Other launches of the account may start from it now.
                progress.lease = None;
            }
            Err(e) if matches!(e.code.as_str(), "account_changed" | "auth_required") => {
                progress.superseded = true;
                progress.lease = None;
            }
            Err(_) => {}
        }
    }
    fn release_lease(&self) {
        let lease = self.progress().lease.take();
        drop(lease);
    }
    fn take_fresh(&self) -> bool {
        std::mem::take(&mut self.progress().fresh)
    }
}
/// Which run a process works for now, and what stops that run. A process that
/// stays open for several turns changes both.
struct Work {
    run_id: String,
    cancel: CancelToken,
}
type SharedWork = Arc<Mutex<Work>>;
fn work(shared: &SharedWork) -> std::sync::MutexGuard<'_, Work> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}
/// What a process was started with and cannot change: another turn needs the
/// same.
#[derive(PartialEq, Eq)]
struct Scope {
    workspace: PathBuf,
    permission: PermissionMode,
    trusted: bool,
    script_cells: bool,
}
/// A started process with everything that belongs to it.
pub(crate) struct Live {
    // Fields drop in order: the process ends, then what OMP leaves on the
    // drive is settled, then the temporary folder goes.
    pub transport: Transport,
    protocol: Protocol,
    /// OMP's conversation on the drive; `None` for every other driver.
    omp: Option<omp::Session>,
    profile: tempfile::TempDir,
    evidence: Evidence,
    /// Snapshot name daemons before branch-scoped snapshots used for this
    /// session; removed after the first new snapshot.
    legacy_snapshot: String,
    /// Whether this launch already tried its first checkpoint.
    checkpointed: bool,
    /// The managed account credential this launch restored; `None` without
    /// a managed profile.
    credential: Option<Arc<CredentialSync>>,
    /// Whether the vendor already reported turn output (so it authenticated).
    responded: bool,
    /// Scopes the vendor's per-connection approval request ids to this
    /// launch, so a later launch of the same run reusing a wire id never
    /// matches an earlier approval.
    launch: String,
    /// The run it works for. A parked launch whose cancellation stopped is not
    /// waiting any more.
    work: SharedWork,
    scope: Scope,
    /// The programs that were running before the first turn: those of the
    /// vendor itself.
    own_programs: BTreeSet<u32>,
    /// The turn of an open conversation; `None` for a process that ends with
    /// its turn.
    turn: Option<Box<omp::Turn>>,
    pending: Option<Pending>,
    text: String,
    /// The ends of the text and of the reasoning shown so far, while they can be
    /// the start of a credential.
    waits: [String; 2],
    tools: BTreeSet<String>,
}
impl Live {
    /// What a client sees of `event`. Its text comes in parts, and a credential
    /// can be split between them.
    fn shown(&mut self, event: RuntimeEvent) -> Vec<RuntimeEvent> {
        let [text_waits, thought_waits] = &mut self.waits;
        match event {
            RuntimeEvent::TextDelta { text } => {
                let text = self.transport.scrub_part(text_waits, &text);
                let shown = (!text.is_empty()).then_some(RuntimeEvent::TextDelta { text });
                shown.into_iter().collect()
            }
            RuntimeEvent::ThinkingDelta { text } => {
                let text = self.transport.scrub_part(thought_waits, &text);
                let shown = (!text.is_empty()).then_some(RuntimeEvent::ThinkingDelta { text });
                shown.into_iter().collect()
            }
            // Nothing is added to a text after one of these.
            RuntimeEvent::UserMessage { .. }
            | RuntimeEvent::ToolProgress {
                status: RuntimeToolStatus::Requested | RuntimeToolStatus::Started,
                ..
            } => self.ends().into_iter().chain([event]).collect(),
            _ => vec![event],
        }
    }
    /// What waited, now that the text is over.
    fn ends(&mut self) -> Vec<RuntimeEvent> {
        let [text, thought] = std::mem::take(&mut self.waits);
        let thought =
            (!thought.is_empty()).then_some(RuntimeEvent::ThinkingDelta { text: thought });
        let text = (!text.is_empty()).then_some(RuntimeEvent::TextDelta { text });
        thought.into_iter().chain(text).collect()
    }
    fn home(&self) -> PathBuf {
        self.profile.path().join("home")
    }
    /// Whether the process can wait for another turn: it runs, nothing the
    /// turn started is left, and nothing it wrote has to be cleaned first.
    fn can_rest(&self) -> bool {
        self.turn.is_some()
            && self.transport.process.is_running()
            && !self.left_programs()
            && self.omp.as_ref().is_some_and(omp::Session::clean)
    }
    /// Whether a program the turn started still runs. One that is just ending
    /// gets a moment.
    fn left_programs(&self) -> bool {
        let until = Instant::now() + Duration::from_millis(300);
        loop {
            let left = match self.transport.process.tree_pids() {
                Ok(tree) => tree.iter().any(|pid| !self.own_programs.contains(pid)),
                Err(_) => true,
            };
            if !left || Instant::now() >= until {
                return left;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    /// Save a credential the vendor refreshed and scrub it from later frames.
    fn keep_credential(&mut self) {
        let Some(sync) = &self.credential else {
            return;
        };
        sync.sync(true);
        if sync.take_fresh()
            && let Ok(secrets) = profiles::credential_secrets(&self.home())
        {
            self.transport.add_secrets(secrets);
        }
    }
    /// The vendor answered with turn output, so it authenticated: a stale
    /// credential it refreshed first is saved, and other launches of the
    /// account may start.
    fn responded(&mut self) {
        if std::mem::replace(&mut self.responded, true) {
            return;
        }
        self.keep_credential();
        if let Some(sync) = &self.credential {
            sync.release_lease();
        }
    }
}
/// End a launch that will not continue: stop its tree, settle what OMP leaves
/// on the drive, keep a credential the vendor refreshed before it ended and
/// let other launches of the account start. Dropping the launch afterwards
/// removes its temporary home with the restored snapshot and credential, and
/// zeroizes the secrets it held.
pub(crate) fn abandon(live: &mut Live) {
    live.transport.stop();
    if let Some(turn) = &mut live.turn {
        turn.stopped();
    }
    if let Some(omp) = &mut live.omp {
        omp.close();
    }
    if let Some(sync) = &live.credential {
        sync.sync(true);
        sync.release_lease();
    }
}
/// Show `events` to the harness, and stop the process when it wants no more.
fn tell(
    live: &mut Live,
    on_event: &mut dyn FnMut(&RuntimeEvent) -> RuntimeControl,
    events: Vec<RuntimeEvent>,
) -> Result<(), RuntimeError> {
    if events
        .iter()
        .any(|event| on_event(event) == RuntimeControl::Pause)
    {
        live.transport.stop();
        return Err(error("interrupted", "Runtime stopped by event consumer"));
    }
    Ok(())
}
/// Show `events` to the harness, and stop the process when it wants no more.
/// Take the launch parked for `run_id` out of `parked` when `evict` says so.
fn take_parked(parked: &Parked, run_id: &str, evict: impl FnOnce(&Live) -> bool) -> Option<Live> {
    let mut map = parked.lock().unwrap_or_else(PoisonError::into_inner);
    if map.get(run_id).is_some_and(evict) {
        map.remove(run_id)
    } else {
        None
    }
}
/// The parts of a launch its watcher looks at. They do not keep it.
struct Watched {
    process: Weak<ManagedProcess>,
    parked: Weak<Parked>,
    conversation: Option<Weak<omp::Conversation>>,
    work: SharedWork,
    credential: Option<Weak<CredentialSync>>,
}
/// Watch one launch until it is dropped. Its tree is killed once its
/// cancellation stops, the gate closes (a vault lock, emergency stop or
/// going offline) or it was silent for its idle limit, also while it waits
/// for an approval; a credential the
/// vendor refreshes is saved as it appears; and a launch parked for an
/// approval, or one that rests between two turns, whose tree ended (killed,
/// exited or silent for too long) is released here, since no thread drives
/// it. Only the entry of this very launch is released, never a newer launch
/// of the same run.
fn watch(watched: Watched, network: NetworkGate, idle: Arc<Idle>) {
    let Watched {
        process,
        parked,
        conversation,
        work: current,
        credential,
    } = watched;
    let mut killed = false;
    let mut polled = Instant::now();
    loop {
        let Some(tree) = process.upgrade() else {
            return;
        };
        let running = tree.is_running();
        let cancelled = work(&current).cancel.is_stopped();
        if running && !killed && (cancelled || !network() || idle.over()) {
            let _ = tree.kill_tree();
            killed = true;
        }
        if running && !killed && polled.elapsed() >= CREDENTIAL_POLL {
            polled = Instant::now();
            if let Some(sync) = credential.as_ref().and_then(Weak::upgrade) {
                sync.sync(false);
            }
        }
        if killed || !running {
            let this = |live: &Live| Arc::ptr_eq(&live.transport.process, &tree);
            let run_id = work(&current).run_id.clone();
            let parked = parked.upgrade();
            if let Some(mut live) = parked.and_then(|p| take_parked(&p, &run_id, this)) {
                drop(tree);
                abandon(&mut live);
                return;
            }
            let conversation = conversation.as_ref().and_then(Weak::upgrade);
            if let Some(rested) = conversation.and_then(|c| c.close(|rest| this(&rest.live))) {
                drop(tree);
                drop(rested);
                return;
            }
        }
        drop(tree);
        std::thread::sleep(Duration::from_millis(25));
    }
}
/// Remove the branch snapshot, or the OMP conversation, `reference` names when
/// it is one of `runtime`'s; anything else is left alone.
pub(crate) fn forget_snapshot(
    state: &State,
    sessions: &omp::Pool,
    runtime: &str,
    reference: &Value,
) -> bool {
    let Some(name) = reference.get("snapshot_id").and_then(Value::as_str) else {
        return false;
    };
    if reference.get("runtime_id").and_then(Value::as_str) != Some(runtime)
        || !State::is_branch_snapshot(runtime, name)
    {
        return false;
    }
    // A process that rests has its conversation open.
    sessions.close(|live| live.evidence.snapshot == name);
    let sealed = state.root.join(name).is_file() && state.remove(name).is_ok();
    omp::Home::of(&state.root, runtime).forget(name) || sealed
}
#[derive(Clone)]
pub struct ExternalRuntime {
    pub(crate) config: RuntimeConfig,
    state: Arc<State>,
    /// The saved configuration list, to notice that this executor is stale.
    configs: Arc<Configs>,
    auth: Arc<AuthService>,
    sandbox: Sandbox,
    network: NetworkGate,
    /// How long a launch may stay silent.
    idle_limit: Duration,
    /// The OMP that came with AiDEX, if the embedder knows of one.
    pub(crate) bundle: Option<Arc<dyn omp::BundledOmp>>,
    live: Arc<Parked>,
    /// The processes of every runtime that stay open between turns.
    pub(crate) sessions: Arc<omp::Pool>,
}
/// What a frame asks for.
enum Requested {
    Nothing,
    /// AiDEX answered it, so nothing else does.
    Answered,
    /// A person decides.
    Decision(Box<Pending>, RuntimeEvent),
}
/// How a turn ended.
enum End {
    /// It waits for a decision.
    Paused(RuntimeResponse),
    Completed,
    /// The user stopped it, and the process can go on.
    Interrupted,
}
/// What is told at the start of a process that asks before it runs a tool.
const SUBAGENTS: &str = "Agents that OMP starts itself run their tools without asking.";
/// Digest of what decides a runtime's credential: its driver, managed
/// profile and auth configuration (a reference's `config_digest`).
fn config_digest(config: &RuntimeConfig) -> String {
    digest(
        json!({"driver":config.driver,"profile":config.profile,"auth":config.auth})
            .to_string()
            .as_bytes(),
    )
}
/// The name of the snapshot of a session's native branch, and of its
/// conversation when OMP keeps it.
fn branch_snapshot(runtime: &str, session: &str, branch: &str) -> String {
    format!(
        "runtime-{}-{}.sealed",
        digest(runtime.as_bytes()),
        digest(format!("{session}:{branch}").as_bytes())
    )
}
fn resume_unavailable(message: &str) -> RuntimeError {
    error("resume_unavailable", message)
}
/// Recovery failures are refusals to resume (the harness then starts a new
/// native session with the transcript); a locked vault stays a locked vault.
fn as_resume_refusal(e: RuntimeError) -> RuntimeError {
    if e.code == "vault_locked" {
        e
    } else {
        resume_unavailable("Encrypted native snapshot evidence is unavailable")
    }
}
/// The closed code a reference records when its snapshot could not be saved.
fn snapshot_failure(e: &RuntimeError) -> &'static str {
    match e.code.as_str() {
        "state_limit" => "state_limit",
        "state_busy" => "state_busy",
        "state_corrupt" => "state_corrupt",
        "vault_locked" => "vault_locked",
        _ => "state_unavailable",
    }
}
impl ExternalRuntime {
    pub(crate) fn new(
        config: RuntimeConfig,
        state: Arc<State>,
        configs: Arc<Configs>,
        auth: Arc<AuthService>,
        sandbox: Sandbox,
        network: NetworkGate,
        idle_limit: Duration,
    ) -> Self {
        Self {
            config,
            state,
            configs,
            auth,
            sandbox,
            network,
            idle_limit,
            bundle: None,
            live: Arc::new(Mutex::new(BTreeMap::new())),
            sessions: Arc::default(),
        }
    }
    /// Keep open processes in `sessions`, which other runtimes use too.
    pub(crate) fn sharing(mut self, sessions: Arc<omp::Pool>) -> Self {
        self.sessions = sessions;
        self
    }
    /// Release the launch of `run_id` parked for an approval decision (a
    /// cancelled, failed or abandoned run): stop its tree, keep a credential
    /// the vendor refreshed, and remove its temporary home with the restored
    /// snapshot and credential. Returns whether one was parked. A later
    /// `Resume` of the run launches normally.
    pub fn release_run(&self, run_id: &str) -> bool {
        let Some(mut live) = take_parked(&self.live, run_id, |_| true) else {
            return false;
        };
        abandon(&mut live);
        true
    }
    /// Release every launch parked for an approval decision (a vault lock,
    /// an emergency stop, going offline). Returns how many were released.
    pub fn release_paused(&self) -> usize {
        let drained =
            std::mem::take(&mut *self.live.lock().unwrap_or_else(PoisonError::into_inner));
        // Every tree is told to stop first, so the waits below overlap.
        for live in drained.values() {
            let _ = live.transport.process.kill_tree();
        }
        let released = drained.len();
        for (_, mut live) in drained {
            abandon(&mut live);
        }
        released
    }
    /// How many launches wait for an approval decision.
    pub fn parked_runs(&self) -> usize {
        self.live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
    /// Remove the native session snapshot a saved reference of this runtime
    /// names: a refused, superseded or deleted native thread. Only this
    /// runtime's branch snapshots (`runtime-<digest(id)>-<branch>.sealed`)
    /// are removed. Best effort; returns whether one was named and is gone.
    pub fn forget_snapshot(&self, reference: &Value) -> bool {
        forget_snapshot(&self.state, &self.sessions, &self.config.id, reference)
    }
    /// Whether a launch parked for an approval still waits for its decision:
    /// its tree runs, its cancellation did not stop and the gate is `open`
    /// (read before the live map is locked).
    fn waiting(live: &Live, open: bool) -> bool {
        open && live.transport.process.is_running() && !work(&live.work).cancel.is_stopped()
    }
    /// Refuse a launch of an executor whose runtime's saved driver, managed
    /// profile or auth changed since it was made (`account_changed`), or
    /// whose runtime was removed (`not_found`): a login binds its account
    /// from a worker thread, and an engine that could not reload its
    /// runtimes then (another external run was active) still holds this
    /// executor with the previous credential. The caller reloads the
    /// runtimes ([`crate::RuntimeManager::executors`]) and tries again.
    fn current(&self) -> Result<(), RuntimeError> {
        match self.configs.get(&self.config.id)? {
            Some(saved) if config_digest(&saved) == config_digest(&self.config) => Ok(()),
            Some(_) => Err(error(
                "account_changed",
                "Runtime account or authentication changed since this runtime was loaded; reload runtimes and try again",
            )),
            None => Err(error("not_found", "Runtime configuration was removed")),
        }
    }
    /// The program to start. The OMP that came with AiDEX is refused when it
    /// is not what AiDEX came with any more.
    fn program(&self) -> Result<PathBuf, RuntimeError> {
        let bundle = self.bundle.as_deref();
        let found = executable(&self.config, self.state.root.parent().unwrap(), bundle);
        match (found, bundle) {
            (Some((_, omp::ExecutableSource::Bundle)), Some(bundle)) => {
                bundle.check().map(|omp| omp.program)
            }
            (Some((program, _)), _) => Ok(program),
            (None, _) => Err(error(
                "runtime_missing",
                missing_omp(&self.config.executable),
            )),
        }
    }
    /// Pi has no native restore: its home is never snapshotted and its
    /// references are never resumable.
    fn resumable(&self) -> bool {
        self.config.driver != Driver::Pi
    }
    /// Codex profile mode: the encrypted account profile is the only credential.
    fn managed_account(&self) -> bool {
        self.config.driver == Driver::Codex
            && self.config.profile.is_some()
            && matches!(self.config.auth, RuntimeAuth::None)
    }
    fn capture(&self) -> Capture<'static> {
        match self.config.driver {
            // Codex regenerates `.tmp` (argv0 tool copies, Windows byte-range
            // locked files) every launch; the account profile record is the one
            // authoritative copy of its managed credential.
            Driver::Codex if self.config.profile.is_some() => {
                Capture::skipping(&[".tmp", "auth.json"])
            }
            Driver::Codex => Capture::skipping(&[".tmp"]),
            _ => Capture::skipping(&[]),
        }
    }
    /// Encrypt `home` as the branch snapshot. A failure never fails the turn:
    /// the caller continues with a reference that is not resumable.
    fn save_snapshot(&self, name: &str, legacy: &str, home: &Path) -> Result<String, &'static str> {
        let saved = self
            .state
            .snapshot_native(name, home, self.capture())
            .and_then(|()| self.state.snapshot_digest(name));
        match saved {
            Ok(evidence) => {
                // Nothing resumes from the pre-branch name any more.
                let _ = self.state.remove(legacy);
                Ok(evidence)
            }
            Err(e) => {
                // A snapshot that cannot be refreshed is not left resumable.
                let _ = self.state.remove(name);
                Err(snapshot_failure(&e))
            }
        }
    }
    /// The digest of the native session as it is now: of its new snapshot, or
    /// of the conversation OMP itself keeps on the drive.
    fn checkpoint(
        &self,
        evidence: &Evidence,
        legacy: &str,
        home: &Path,
        omp: Option<&omp::Session>,
    ) -> Result<String, &'static str> {
        match omp {
            Some(omp) => {
                let _ = self.state.remove(legacy);
                omp.digest().map_err(|e| snapshot_failure(&e))
            }
            None => self.save_snapshot(&evidence.snapshot, legacy, home),
        }
    }
    fn refresh_snapshot(&self, live: &mut Live) {
        if !self.resumable() {
            // Nothing resumes this driver's sessions, so no snapshot is kept;
            // one an older daemon saved is never restored either.
            let _ = self.state.remove(&live.legacy_snapshot);
            return;
        }
        let saved = self.checkpoint(
            &live.evidence,
            &live.legacy_snapshot,
            &live.home(),
            live.omp.as_ref(),
        );
        match saved {
            Ok(evidence) => {
                live.evidence.snapshot_digest = Some(evidence);
                live.evidence.snapshot_error = None;
            }
            Err(code) => {
                live.evidence.snapshot_digest = None;
                live.evidence.snapshot_error = Some(code);
            }
        }
    }
    fn reference(&self, protocol: &Protocol, e: &Evidence) -> Value {
        let resumable = e.snapshot_digest.is_some();
        let mut reference = json!({"runtime_id":self.config.id,"native_session_id":protocol.session,"native_turn_id":protocol.turn,"snapshot_id":e.snapshot,"snapshot_digest":e.snapshot_digest,"run_id":e.run_id,"session_id":e.session_id,"account_revision":e.account_revision,"config_digest":e.config_digest,"credential_binding":e.credential_binding.evidence(),"native_branch_id":if resumable {json!(e.native_branch_id)} else {Value::Null}});
        if let Some(code) = e.snapshot_error {
            reference["snapshot_error"] = json!(code);
        }
        reference
    }
    /// The native branch a Resume continues, from a reference bound to one.
    fn resume_branch(&self, r: &RuntimeRequest) -> Result<String, RuntimeError> {
        r.runtime_ref
            .as_ref()
            .filter(|reference| is_resumable_reference(reference))
            .and_then(|reference| reference["native_branch_id"].as_str())
            .filter(|branch| branch.len() <= 128)
            .map(str::to_owned)
            .ok_or_else(|| {
                resume_unavailable(
                    "No bound native branch to resume; continue with a transcript handoff",
                )
            })
    }
    /// Every check runs before a process starts: a refusal leaves nothing to
    /// clean up, so the harness can start a new native session instead.
    fn verify_resume(
        &self,
        r: &RuntimeRequest,
        evidence: &Evidence,
        home: &Path,
    ) -> Result<(), RuntimeError> {
        let reference = r
            .runtime_ref
            .as_ref()
            .ok_or_else(|| resume_unavailable("A native session reference is required"))?;
        if reference["runtime_id"] != self.config.id
            || reference["session_id"] != r.session_id
            || reference["run_id"].as_str().is_none_or(str::is_empty)
            || reference["snapshot_id"] != evidence.snapshot
            || reference["account_revision"] != json!(evidence.account_revision)
            || reference["config_digest"] != evidence.config_digest
            || reference["credential_binding"] != evidence.credential_binding.evidence()
            || reference["native_session_id"]
                .as_str()
                .is_none_or(str::is_empty)
        {
            return Err(resume_unavailable(
                "Native reference does not match this runtime, session, account or credential",
            ));
        }
        if self.config.driver == Driver::Omp {
            // OMP keeps the conversation itself; opening it checks the digest.
            return Ok(());
        }
        let saved = self
            .state
            .snapshot_digest(&evidence.snapshot)
            .map_err(as_resume_refusal)?;
        if reference["snapshot_digest"].as_str() != Some(saved.as_str()) {
            return Err(resume_unavailable(
                "Encrypted native snapshot evidence changed",
            ));
        }
        // A snapshot removed since its digest was read is missing evidence too.
        if !self
            .state
            .restore(&evidence.snapshot, home)
            .map_err(as_resume_refusal)?
        {
            return Err(resume_unavailable(
                "Encrypted native snapshot evidence is missing",
            ));
        }
        Ok(())
    }
    /// Start a process and, to `begin` a turn, send it. With a `turn` of an
    /// open conversation the process can stay open after it.
    fn launch(
        &self,
        r: &RuntimeRequest,
        cancel: &CancelToken,
        begin: bool,
        turn: Option<Box<omp::Turn>>,
        on_event: Option<&mut dyn FnMut(&RuntimeEvent) -> RuntimeControl>,
    ) -> Result<Live, RuntimeError> {
        if !(self.network)() {
            return Err(error(
                "offline_refused",
                "External runtimes are paused: offline mode, a locked vault or an emergency stop",
            ));
        }
        if cancel.is_stopped() {
            return Err(error("cancelled", "Runtime cancelled"));
        }
        self.current()?;
        let executable = self.program()?;
        let resume = r.operation == RuntimeOperation::Resume;
        // A binding that changed is a refusal to resume; for a new launch it is
        // an ordinary account change.
        let binding_refusal = |e: RuntimeError| {
            if resume && e.code == "account_changed" {
                resume_unavailable("Runtime credential changed since the native session started")
            } else {
                e
            }
        };
        let native_branch_id = if resume {
            self.resume_branch(r)?
        } else {
            r.run_id.clone()
        };
        // The sockets OMP makes in it need a short path.
        let profile = self.state.temp_home(if self.config.driver == Driver::Omp {
            "omp-"
        } else {
            "aidex-runtime-"
        })?;
        let home = profile.path().join("home");
        std::fs::create_dir_all(&home)
            .map_err(|_| error("state_unavailable", "Runtime home unavailable"))?;
        let account_revision = self
            .config
            .profile
            .as_ref()
            .map(|profile| self.state.account_revision(profile))
            .transpose()?
            .flatten();
        let mut evidence = Evidence {
            snapshot: branch_snapshot(&self.config.id, &r.session_id, &native_branch_id),
            snapshot_digest: None,
            snapshot_error: None,
            run_id: r.run_id.clone(),
            session_id: r.session_id.clone(),
            account_revision,
            config_digest: config_digest(&self.config),
            credential_binding: CredentialBinding::capture(
                &self.config.auth,
                &self.state,
                &self.auth,
            )?,
            native_branch_id,
        };
        let legacy_snapshot = State::legacy_snapshot(&self.config.id, &r.session_id);
        if resume {
            self.verify_resume(r, &evidence, &home)?;
            evidence.snapshot_digest = r
                .runtime_ref
                .as_ref()
                .and_then(|reference| reference["snapshot_digest"].as_str().map(str::to_owned));
        }
        // A selected managed profile is encrypted input, never a raw host login
        // home, and it outranks a credential inside an older session snapshot.
        let mut credential = None;
        if let Some(selected) = &self.config.profile {
            // Another launch of the account may be refreshing the rotating
            // refresh token the stored profile still holds: start from what
            // it saves once it is past that point.
            let lease = if self.config.driver == Driver::Codex {
                match self.state.lease_profile(selected, LEASE_WAIT, &|| {
                    cancel.is_stopped() || !(self.network)()
                }) {
                    Lease::Held(lease) => Some(lease),
                    Lease::TimedOut => None,
                    Lease::Stopped => {
                        return Err(error("cancelled", "Runtime launch cancelled"));
                    }
                }
            } else {
                None
            };
            if self.config.driver == Driver::Codex {
                let _ = std::fs::remove_file(home.join("auth.json"));
            }
            let restored = self
                .state
                .restore(&profiles::profile_record(selected), &home)?;
            if !restored && self.managed_account() {
                return Err(error(
                    "auth_required",
                    "Managed account is signed out; connect it before using this runtime",
                ));
            }
            if restored
                && self.config.driver == Driver::Codex
                && let Ok(restored) = profiles::credential_digest(&home)
            {
                credential = Some(Arc::new(CredentialSync {
                    state: self.state.clone(),
                    profile: selected.clone(),
                    revision: evidence.account_revision.clone(),
                    home: home.clone(),
                    progress: Mutex::new(Progress {
                        saved: restored.clone(),
                        seen: restored,
                        stamp: credential_stamp(&home),
                        superseded: false,
                        fresh: false,
                        lease,
                    }),
                    _use: self.state.use_profile(selected),
                }));
            }
        }
        let cwd = PathBuf::from(&r.workspace.as_ref().unwrap().root);
        let mut omp = None;
        let mut scope = Scope {
            workspace: cwd.clone(),
            permission: r.permission_mode,
            trusted: false,
            script_cells: false,
        };
        if self.config.driver == Driver::Omp {
            let opening = match &evidence.snapshot_digest {
                _ if !begin => omp::Opening::New(None),
                Some(digest) => omp::Opening::Saved {
                    snapshot: &evidence.snapshot,
                    digest,
                    // Recovering a run continues from what it did.
                    keep_later: r
                        .runtime_ref
                        .as_ref()
                        .is_some_and(|reference| reference["run_id"] == r.run_id),
                },
                None => omp::Opening::New(Some(&evidence.snapshot)),
            };
            let home = omp::Home::of(&self.state.root, &self.config.id);
            let workspace = &r.workspace.as_ref().unwrap().workspace_id;
            // A list of models needs nothing a project brings.
            let trusted =
                begin && omp::trusted(&self.state, self.config.driver, workspace, &cwd, cancel)?;
            scope.trusted = trusted;
            scope.script_cells = omp::script_cells(&cwd, trusted);
            omp = Some(omp::launch(
                home,
                profile.path(),
                &cwd,
                trusted,
                r.permission_mode,
                turn.is_some(),
                &opening,
            )?);
        }
        let start = omp.as_ref().map_or(&cwd, |omp| &omp.cwd);
        let mut request = SandboxRequest::new(SandboxLevel::Brokered, start, profile.path())
            .with_mount(Mount::read_write(&cwd))
            .with_network(NetworkMode::Normal)
            .with_limits(ResourceLimits {
                max_output_bytes: crate::transport::MAX_OUTPUT,
                ..Default::default()
            });
        let mut args = self.config.argv.clone();
        args.extend(self.config.driver.info().command);
        let mut secrets: Vec<Zeroizing<String>> = vec![];
        if self.config.driver == Driver::Codex {
            // Codex never reaches the host keyring: credentials stay in the
            // app-owned home that AiDEX encrypts.
            args.extend(["-c".into(), "cli_auth_credentials_store=\"file\"".into()]);
            if credential.is_some() {
                secrets.extend(profiles::credential_secrets(&home)?);
            }
        }
        match &self.config.auth {
            RuntimeAuth::None => {}
            RuntimeAuth::CodexOauth { provider_id } => {
                if self.config.driver != Driver::Codex {
                    return Err(error(
                        "invalid_config",
                        "Codex OAuth can only authenticate Codex",
                    ));
                }
                let secret = self
                    .auth
                    .resolve(provider_id, &format!("oauth.{provider_id}.access"))
                    .map_err(|_| {
                        error(
                            "auth_required",
                            "Connect the shared ChatGPT account before using Codex",
                        )
                    })?;
                let token = Zeroizing::new(
                    String::from_utf8(secret.expose().to_vec())
                        .map_err(|_| error("auth_required", "Invalid credential encoding"))?,
                );
                request.env.push(("ACCESS_TOKEN".into(), token.to_string()));
                secrets.push(token);
                args.extend(["-c".into(),"model_provider=\"aidex_chatgpt\"".into(),"-c".into(),"model_providers.aidex_chatgpt.name=\"AiDEX\"".into(),"-c".into(),"model_providers.aidex_chatgpt.base_url=\"https://api.openai.com/v1\"".into(),"-c".into(),"model_providers.aidex_chatgpt.wire_api=\"responses\"".into(),"-c".into(),"model_providers.aidex_chatgpt.env_key=\"ACCESS_TOKEN\"".into(),"-c".into(),"model_providers.aidex_chatgpt.requires_openai_auth=false".into(),"-c".into(),"shell_environment_policy.exclude=[\"ACCESS_TOKEN\",\"OPENAI_API_KEY\",\"CODEX_API_KEY\"]".into()]);
            }
            RuntimeAuth::Vault {
                secret_name,
                env_name,
            } => {
                let secret = evidence
                    .credential_binding
                    .vault_secret(&self.state, &self.config.id, secret_name)
                    .map_err(binding_refusal)?;
                let token = Zeroizing::new(
                    String::from_utf8(secret.expose().to_vec())
                        .map_err(|_| error("auth_required", "Credential must be UTF-8"))?,
                );
                request.env.push((env_name.clone(), token.to_string()));
                secrets.push(token);
                if self.config.driver == Driver::Codex {
                    args.extend([
                        "-c".into(),
                        format!(
                            "shell_environment_policy.exclude=[{}]",
                            serde_json::to_string(env_name).unwrap()
                        ),
                    ]);
                }
            }
        }
        let home_string = home.to_string_lossy().into_owned();
        // OMP finds its files through its home, and each of these would move
        // some of them.
        for name in [
            "CODEX_HOME",
            "CLAUDE_CONFIG_DIR",
            "PI_CODING_AGENT_DIR",
            "OMP_CODING_AGENT_DIR",
            "MUSE_HOME",
            "GROK_HOME",
            "GEMINI_CLI_HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_CACHE_HOME",
        ]
        .into_iter()
        .filter(|_| omp.is_none())
        {
            request.env.push((name.into(), home_string.clone()));
        }
        if omp.is_none() {
            request.env.push(("MUSE_NO_AUTO_UPDATE".into(), "1".into()));
        }
        if self.config.driver == Driver::ClaudeCode {
            args.push("--dangerously-skip-permissions".into());
            args.push("--max-turns".into());
            args.push(r.max_steps.to_string());
        }
        if self.config.driver == Driver::Pi {
            args.extend([
                "--session-dir".into(),
                home.join("sessions").to_string_lossy().into_owned(),
            ]);
        }
        let mut protocol = Protocol::new(self.config.driver);
        let omp = omp.map(|launch| {
            request.env.extend(launch.env);
            request
                .env_allowlist
                .extend(launch.host_variables.iter().map(|name| (*name).to_owned()));
            secrets.extend(launch.secrets);
            request.home_dir = Some(launch.home);
            args.extend(launch.args);
            let mut session = launch.session;
            session.secrets = secrets.clone();
            protocol.omp.conversation = session.file.clone();
            protocol.omp.session = session.id.clone();
            protocol.omp.continued = session.continued;
            protocol.omp.live = turn.is_some();
            protocol.omp.trusted = scope.trusted;
            protocol.omp.effort = turn.as_ref().and_then(|turn| turn.wanted_effort());
            session
        });
        if matches!(self.config.driver, Driver::ClaudeCode | Driver::Cursor) {
            if let Some(model) = &r.model {
                args.extend(["--model".into(), model.clone()]);
            }
            if resume
                && let Some(id) = r
                    .runtime_ref
                    .as_ref()
                    .and_then(|v| v["native_session_id"].as_str())
            {
                args.extend(["--resume".into(), id.into()]);
            }
            args.push(prompt(r, resume && r.runtime_ref.is_none()));
        }
        let plan = self.sandbox.negotiate(&request).map_err(|_| {
            error(
                "scope_unsupported",
                "Requested runtime process controls are unavailable on this host",
            )
        })?;
        // The credential the process receives is the one the reference binds.
        evidence
            .credential_binding
            .verify(&self.config.auth, &self.state, &self.auth)
            .map_err(binding_refusal)?;
        if cancel.is_stopped() || !(self.network)() {
            return Err(error("cancelled", "Runtime launch cancelled"));
        }
        let process = self
            .sandbox
            .spawn_interactive(&plan, CommandSpec::new(executable).args(args))
            .map_err(|_| {
                error(
                    "launch_failed",
                    "Configured runtime executable could not be launched",
                )
            })?;
        let idle = Idle::new(self.idle_limit);
        let mut transport = Transport::new(process, secrets, idle.clone());
        if self.config.driver == Driver::Omp {
            transport = transport
                .without_total_limit()
                .with_text(omp::outside_workspace);
        }
        let mut live = Live {
            transport,
            protocol,
            omp,
            profile,
            evidence,
            legacy_snapshot,
            checkpointed: false,
            credential,
            responded: false,
            launch: uuid(),
            work: Arc::new(Mutex::new(Work {
                run_id: r.run_id.clone(),
                cancel: cancel.clone(),
            })),
            scope,
            own_programs: BTreeSet::new(),
            turn,
            pending: None,
            text: String::new(),
            waits: Default::default(),
            tools: BTreeSet::new(),
        };
        // The original cancellation token remains effective while execute has
        // returned WaitingApproval. The watcher owns only weak handles, and the
        // gate also closes when the vault locks or an emergency stop begins.
        let watched = Watched {
            process: Arc::downgrade(&live.transport.process),
            parked: Arc::downgrade(&self.live),
            conversation: live
                .turn
                .as_ref()
                .map(|turn| Arc::downgrade(turn.conversation())),
            work: live.work.clone(),
            credential: live.credential.as_ref().map(Arc::downgrade),
        };
        let network = self.network.clone();
        std::thread::spawn(move || watch(watched, network, idle));
        if let Err(e) = self.start_turn(&mut live, r, cancel, begin, on_event) {
            let e = self.named_stop(&live, cancel, e);
            abandon(&mut live);
            return Err(e);
        }
        Ok(live)
    }
    /// Initialize the protocol and, for a turn, open the native session: its
    /// checkpoint is saved and reported before the turn is sent.
    fn start_turn(
        &self,
        live: &mut Live,
        r: &RuntimeRequest,
        cancel: &CancelToken,
        begin: bool,
        mut on_event: Option<&mut dyn FnMut(&RuntimeEvent) -> RuntimeControl>,
    ) -> Result<(), RuntimeError> {
        // One that rested since its last turn is past that.
        if live.protocol.session.is_empty() {
            live.protocol.initialize(&mut live.transport, cancel)?;
        }
        if !begin {
            return Ok(());
        }
        let home = live.home();
        let Live {
            transport,
            protocol,
            omp,
            evidence,
            legacy_snapshot,
            checkpointed,
            own_programs,
            turn,
            ..
        } = live;
        let process = transport.process.clone();
        protocol.begin(transport, r, cancel, &mut |protocol| {
            *checkpointed = true;
            if turn.is_some() && own_programs.is_empty() {
                own_programs.extend(process.tree_pids().unwrap_or_default());
            }
            if !self.resumable() {
                return Ok(());
            }
            match self.checkpoint(evidence, legacy_snapshot, &home, omp.as_ref()) {
                Ok(saved) => {
                    evidence.snapshot_digest = Some(saved);
                    evidence.snapshot_error = None;
                    let reference = self.reference(protocol, evidence);
                    if on_event.as_mut().is_some_and(|callback| {
                        callback(&RuntimeEvent::SessionStarted {
                            runtime_ref: reference,
                        }) == RuntimeControl::Pause
                    }) {
                        return Err(error(
                            "interrupted",
                            "Native session checkpoint was refused before turn execution",
                        ));
                    }
                    if let Some(omp) = omp {
                        omp.referenced = true;
                    }
                }
                // Continue without a checkpoint; the reference is not resumable.
                Err(code) => {
                    evidence.snapshot_digest = None;
                    evidence.snapshot_error = Some(code);
                }
            }
            Ok(())
        })?;
        if let Some(turn) = &mut live.turn {
            let message = r.messages.last().map(|m| m.content.clone());
            turn.begins(&live.protocol.omp, message.unwrap_or_default());
        }
        Ok(())
    }
    /// Go on with the process that rests in the turn's conversation, if this
    /// turn continues what it has and needs what it was started with. `Err`
    /// gives the turn back for a new process.
    fn wake(
        &self,
        r: &RuntimeRequest,
        cancel: &CancelToken,
        turn: Box<omp::Turn>,
        on_event: &mut dyn FnMut(&RuntimeEvent) -> RuntimeControl,
    ) -> Result<Result<Live, RuntimeError>, Box<omp::Turn>> {
        let Some(mut rest) = turn.conversation().take() else {
            return Err(turn);
        };
        let Some(request) = self.continues(&rest, r, cancel) else {
            abandon(&mut rest.live);
            return Err(turn);
        };
        let mut live = rest.live;
        *work(&live.work) = Work {
            run_id: r.run_id.clone(),
            cancel: cancel.clone(),
        };
        live.evidence.run_id.clone_from(&r.run_id);
        live.checkpointed = false;
        live.text.clear();
        live.waits = Default::default();
        live.tools.clear();
        // A command OMP ran itself leaves no message.
        live.protocol.omp.continued = live.omp.as_ref().is_none_or(omp::Session::has_messages);
        live.protocol.omp.effort = turn.wanted_effort();
        live.turn = Some(turn);
        match self.start_turn(&mut live, &request, cancel, true, Some(on_event)) {
            Ok(()) => Ok(Ok(live)),
            Err(e) => {
                live.transport.stop();
                // Nothing of the turn was reported or sent, so a new process
                // can start it. That does not help a model that reads no images.
                let again = !live.checkpointed
                    && e.code != RuntimeError::IMAGES_UNSUPPORTED
                    && !cancel.is_stopped()
                    && (self.network)();
                let turn = live.turn.take_if(|_| again);
                abandon(&mut live);
                turn.map_or(Ok(Err(e)), Err)
            }
        }
    }
    /// The request for a process that rests, `None` when it does not fit.
    fn continues(
        &self,
        rest: &omp::Rest,
        r: &RuntimeRequest,
        cancel: &CancelToken,
    ) -> Option<RuntimeRequest> {
        let live = &rest.live;
        let reference = r.runtime_ref.as_ref()?;
        let workspace = r.workspace.as_ref()?;
        let root = PathBuf::from(&workspace.root);
        let same = [
            "runtime_id",
            "session_id",
            "native_session_id",
            "native_branch_id",
            "snapshot_id",
            "snapshot_digest",
            "account_revision",
            "config_digest",
            "credential_binding",
        ]
        .iter()
        .all(|key| reference[key] == rest.reference[key]);
        let trusted = || {
            let trust = omp::trusted(
                &self.state,
                self.config.driver,
                &workspace.workspace_id,
                &root,
                cancel,
            );
            trust.is_ok_and(|trusted| {
                trusted == live.scope.trusted
                    && omp::script_cells(&root, trusted) == live.scope.script_cells
            })
        };
        // OMP's own choice of a model cannot be selected again.
        let model = r.model.is_some() || live.protocol.omp.model.is_none();
        let fits = r.operation == RuntimeOperation::Resume
            // Recovering a run takes a new look at what it did.
            && reference["run_id"] != r.run_id
            && same
            && model
            && live.scope.workspace == root
            && live.scope.permission == r.permission_mode
            && trusted()
            && live
                .evidence
                .credential_binding
                .verify(&self.config.auth, &self.state, &self.auth)
                .is_ok()
            && (self.network)()
            && live.transport.process.is_running()
            && live.transport.idle.again();
        if !fits {
            return None;
        }
        let mut request = r.clone();
        if let Some(message) = &rest.interrupted {
            // The process has the interrupted turn as it was. When that turn
            // is not in the conversation any more, it has to go there too.
            let kept = r.messages.first().is_some_and(|m| m.content == *message);
            if !kept || r.messages.len() < 2 {
                return None;
            }
            request.messages.drain(..r.messages.len() - 1);
        }
        Some(request)
    }
    /// What the vendor asks for in `v`, for a runtime with JSON-RPC requests.
    fn approval(
        &self,
        live: &Live,
        r: &RuntimeRequest,
        v: &Value,
    ) -> Result<Option<(Pending, RuntimeEvent)>, RuntimeError> {
        if !is_approval_request(v) {
            return Ok(None);
        }
        let method = v["method"].as_str().unwrap_or("");
        let params = &v["params"];
        if !live.protocol.owns(params) {
            return Err(error(
                "approval_mismatch",
                "Unowned native approval request",
            ));
        }
        let wire = v["id"].clone();
        if !wire.is_string() && !wire.is_i64() {
            return Err(error(
                "protocol_error",
                "Invalid native approval request ID",
            ));
        }
        let tool = if method == "session/request_permission" {
            params
                .pointer("/toolCall/title")
                .and_then(Value::as_str)
                .unwrap_or("external_tool")
        } else {
            method
        };
        let (allow, deny) = if method == "session/request_permission" {
            let options = params["options"]
                .as_array()
                .ok_or_else(|| error("protocol_error", "Approval options missing"))?;
            let allow = options
                .iter()
                .find(|v| v["kind"] == "allow_once")
                .and_then(|v| v["optionId"].as_str());
            let deny = options
                .iter()
                .find(|v| v["kind"] == "reject_once")
                .and_then(|v| v["optionId"].as_str());
            (
                allow
                    .map(|id| json!({"outcome":{"outcome":"selected","optionId":id}}))
                    .unwrap_or(json!({"outcome":{"outcome":"cancelled"}})),
                deny.map(|id| json!({"outcome":{"outcome":"selected","optionId":id}}))
                    .unwrap_or(json!({"outcome":{"outcome":"cancelled"}})),
            )
        } else if method == "approval/request" {
            return Err(error(
                "unsupported",
                "MSP approval choice protocol needs a supported offered choice; full access mode should not issue approvals",
            ));
        } else {
            (json!({"decision":"accept"}), json!({"decision":"decline"}))
        };
        let answer = |result: Value| json!({"jsonrpc":"2.0","id":wire,"result":result});
        let answers = (answer(allow), answer(deny));
        Ok(Some(self.pending(live, r, &wire, tool, params, answers)))
    }
    /// A request for a decision about a call of `tool`, which the frames
    /// `answers` allow and deny. The harness computes the same fingerprint
    /// from the event.
    fn pending(
        &self,
        live: &Live,
        r: &RuntimeRequest,
        wire: &Value,
        tool: &str,
        params: &Value,
        answers: (Value, Value),
    ) -> (Pending, RuntimeEvent) {
        // Vendors number requests per connection, so a later launch of the
        // same run (a recovery resume) reuses wire ids: the id the harness
        // sees is scoped to this launch, and only the reply uses the wire id.
        let request_id = format!("{}:{}", live.launch, wire);
        let tool = aidex_events::redact_text(tool).into_owned();
        let mut reference = self.reference(&live.protocol, &live.evidence);
        reference["native_request_id"] = wire.clone();
        reference["approval_digest"] = json!(digest(params.to_string().as_bytes()));
        let arguments = sanitize_json(params.clone());
        let fingerprint=digest(json!({"runtime":self.config.id,"session":r.session_id,"run":r.run_id,"workspace":r.workspace,"permission":r.permission_mode,"request":request_id,"tool":tool,"arguments":arguments,"reference":reference}).to_string().as_bytes());
        let event = RuntimeEvent::ApprovalRequest {
            request_id: request_id.clone(),
            tool_name: tool,
            arguments,
            summary: "Review vendor tool request before execution".into(),
            runtime_ref: reference.clone(),
        };
        let (allow, deny) = answers;
        let pending = Pending {
            request_id,
            reference,
            fingerprint,
            allow,
            deny,
        };
        (pending, event)
    }
    /// What the vendor asks for in `v`. AiDEX answers some of it itself.
    fn requested(
        &self,
        live: &mut Live,
        r: &RuntimeRequest,
        v: &Value,
    ) -> Result<Requested, RuntimeError> {
        if self.config.driver != Driver::Omp {
            if is_approval_request(v) {
                self.requests(live);
            }
            let request = self.approval(live, r, v)?;
            return Ok(request.map_or(Requested::Nothing, |(pending, event)| {
                Requested::Decision(Box::new(pending), event)
            }));
        }
        let calls = &mut live.protocol.omp.calls;
        calls.observe(v);
        let Some(ask) = calls.ask(v) else {
            // Without an open conversation nobody could answer it.
            let asked = match &mut live.turn {
                Some(turn) => turn.dialog(&live.transport, v)?,
                None => false,
            };
            return Ok(if asked {
                Requested::Answered
            } else {
                Requested::Nothing
            });
        };
        let interrupted = live.turn.as_ref().is_some_and(|turn| turn.interrupted());
        let edits = live.scope.permission == PermissionMode::AutoAcceptEdits;
        if interrupted || (edits && ask.edits_only(&live.scope.workspace)) {
            live.transport.send(ask.answer(!interrupted))?;
            return Ok(Requested::Answered);
        }
        self.requests(live);
        let answers = (ask.answer(true), ask.answer(false));
        let (pending, event) =
            self.pending(live, r, &v["id"], &ask.tool, &ask.arguments(), answers);
        Ok(Requested::Decision(Box::new(pending), event))
    }
    /// The vendor asks for a decision: the reference to continue from covers
    /// the native state it is about.
    fn requests(&self, live: &mut Live) {
        self.refresh_snapshot(live);
        live.responded();
        live.keep_credential();
    }
    /// Run the turn to completion or to an approval pause. A paused launch
    /// is parked for the decision until it is answered, released
    /// ([`Self::release_run`], [`Self::release_paused`]), superseded by a
    /// `Resume` of its run, or its watcher sees its tree end; a failed one is
    /// stopped, and a credential the vendor refreshed before it failed is
    /// kept.
    fn drive(
        &self,
        mut live: Live,
        r: &RuntimeRequest,
        on_event: &mut dyn FnMut(&RuntimeEvent) -> RuntimeControl,
        cancel: &CancelToken,
    ) -> Result<RuntimeResponse, RuntimeError> {
        let mut ended = self.turn(&mut live, r, on_event, cancel);
        if !matches!(&ended, Err(e) if e.code == "interrupted") {
            let ends = live.ends();
            let told = tell(&mut live, on_event, ends);
            ended = ended.and_then(|end| told.map(|()| end));
        }
        match ended {
            Ok(End::Paused(response)) => {
                if let Some(turn) = &mut live.turn
                    && !turn.pauses(&live.protocol.omp)
                {
                    abandon(&mut live);
                    return Err(error("cancelled", "The turn was interrupted"));
                }
                let replaced = self
                    .live
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(r.run_id.clone(), live);
                if let Some(mut replaced) = replaced {
                    abandon(&mut replaced);
                }
                Ok(response)
            }
            Ok(End::Completed) => Ok(self.finish(live)),
            Ok(End::Interrupted) => {
                self.finish(live);
                Err(error("cancelled", "The turn was interrupted"))
            }
            Err(e) => {
                let e = self.named_stop(&live, cancel, e);
                abandon(&mut live);
                Err(e)
            }
        }
    }
    /// A launch that AiDEX stopped fails with what its end looks like from
    /// here: a closed process, or a session that could not be reopened. Say
    /// that it was stopped, and by what.
    fn named_stop(&self, live: &Live, cancel: &CancelToken, e: RuntimeError) -> RuntimeError {
        if !matches!(e.code.as_str(), "process_closed" | "resume_unavailable") {
            return e;
        }
        if cancel.is_stopped() {
            return error("cancelled", "Runtime cancelled");
        }
        // A session that could not be reopened may have told AiDEX so while its
        // process still runs.
        let killed_by = || {
            let ended = live.transport.process.wait_timeout(Duration::from_secs(1));
            ended.ok().flatten()?.killed_by
        };
        let stop = match (e.code == "process_closed").then(killed_by).flatten() {
            Some(KillReason::Stopped(StopReason::EmergencyStop)) => {
                "An emergency stop ended the external runtime"
            }
            Some(KillReason::Stopped(StopReason::DaemonShutdown)) => {
                "The external runtime was stopped because AiDEX is closing"
            }
            Some(KillReason::Stopped(StopReason::DriveRemoved)) => {
                "The external runtime was stopped because the drive was removed"
            }
            // The watcher stops a launch whose gate closed, which may be open
            // again by now.
            Some(KillReason::Requested) => PAUSED,
            _ if !(self.network)() => PAUSED,
            _ => return e,
        };
        error("offline_refused", stop)
    }
    fn turn(
        &self,
        live: &mut Live,
        r: &RuntimeRequest,
        on_event: &mut dyn FnMut(&RuntimeEvent) -> RuntimeControl,
        cancel: &CancelToken,
    ) -> Result<End, RuntimeError> {
        loop {
            if !(self.network)() {
                live.transport.stop();
                return Err(error("offline_refused", PAUSED));
            }
            let step = match &mut live.turn {
                Some(turn) => turn.next(&mut live.protocol.omp, &mut live.transport, cancel),
                None => live
                    .protocol
                    .next(&mut live.transport, cancel)
                    .map(omp::Step::Frame),
            };
            let interrupted = live.turn.as_ref().is_some_and(|turn| turn.interrupted());
            let v = match step {
                // The reply is complete; what went silent is work the vendor
                // left running behind it. The user learns that it was stopped.
                Err(e) if e.code == "idle_timeout" && live.protocol.answered() => {
                    let gap = if live.text.is_empty() { "" } else { "\n\n" };
                    let text = format!("{gap}{STOPPED_WORK}");
                    live.text.push_str(&text);
                    let shown = live.shown(RuntimeEvent::TextDelta { text });
                    tell(live, on_event, shown)?;
                    return Ok(End::Completed);
                }
                Ok(omp::Step::Settled) if interrupted => return Ok(End::Interrupted),
                // The prompt has its own outcome, a message after it does not.
                Ok(omp::Step::Settled) => {
                    return match live.protocol.omp.failed.take() {
                        Some(e) => Err(e),
                        None => Ok(End::Completed),
                    };
                }
                Ok(omp::Step::Events(events)) => {
                    tell(live, on_event, events)?;
                    continue;
                }
                Ok(omp::Step::Frame(frame)) => frame,
                Err(e) => return Err(e),
            };
            if live
                .credential
                .as_ref()
                .is_some_and(|sync| sync.take_fresh())
                && let Ok(secrets) = profiles::credential_secrets(&live.home())
            {
                // The watcher saw a refreshed credential: frames decoded from
                // now on are scrubbed of it too.
                live.transport.add_secrets(secrets);
            }
            if matches!(self.config.driver, Driver::ClaudeCode | Driver::Cursor) {
                // Only the root session identity is the native session; it is
                // fixed by its first frame, and subagent frames never replace it.
                if v["parent_tool_use_id"].is_null() && v["session_id"].is_string() {
                    let id = crate::protocol::required(&v, "/session_id")?;
                    if !live.protocol.session.is_empty() && live.protocol.session != id {
                        live.transport.stop();
                        return Err(error(
                            "protocol_error",
                            "Runtime changed the root native session identity",
                        ));
                    }
                    live.protocol.session = id;
                    if !live.checkpointed {
                        live.checkpointed = true;
                        self.refresh_snapshot(live);
                        if live.evidence.snapshot_digest.is_some()
                            && on_event(&RuntimeEvent::SessionStarted {
                                runtime_ref: self.reference(&live.protocol, &live.evidence),
                            }) == RuntimeControl::Pause
                        {
                            live.transport.stop();
                            return Err(error(
                                "interrupted",
                                "Native session checkpoint was refused",
                            ));
                        }
                    }
                }
            }
            match self.requested(live, r, &v)? {
                Requested::Nothing => {}
                Requested::Answered => continue,
                Requested::Decision(pending, event) => {
                    let ends = live.ends();
                    tell(live, on_event, ends)?;
                    if on_event(&event) == RuntimeControl::Pause {
                        let reference = self.reference(&live.protocol, &live.evidence);
                        live.pending = Some(*pending);
                        return Ok(End::Paused(RuntimeResponse {
                            status: RuntimeStatus::WaitingApproval,
                            runtime_ref: Some(reference),
                            message: None,
                        }));
                    }
                    // A Continue callback is observation, never an implicit approval grant.
                    live.transport.send(pending.deny)?;
                    continue;
                }
            }
            if let Some(refusal) = live.protocol.refusal(&v) {
                live.transport.send(refusal)?;
                continue;
            }
            let mut events = live.protocol.events(&v);
            if let Some(text) = live.protocol.assistant_text(&v, &live.text) {
                events.insert(0, RuntimeEvent::TextDelta { text });
            }
            if !events.is_empty() {
                live.responded();
            }
            for event in events {
                match &event {
                    RuntimeEvent::TextDelta { text } => {
                        live.text.push_str(text);
                        if live.text.len() > r.max_tokens as usize * 16 {
                            live.transport.stop();
                            return Err(error(
                                "output_limit",
                                "Runtime response exceeded AiDEX output budget",
                            ));
                        }
                    }
                    // The reply starts again after it.
                    RuntimeEvent::UserMessage { .. } => live.text.clear(),
                    RuntimeEvent::ToolProgress {
                        call_id,
                        status: RuntimeToolStatus::Started | RuntimeToolStatus::Requested,
                        ..
                    } => {
                        live.tools.insert(call_id.clone());
                        if live.tools.len() > r.max_steps as usize {
                            live.transport.stop();
                            return Err(error(
                                "step_limit",
                                "Runtime exceeded tool observation budget",
                            ));
                        }
                    }
                    _ => {}
                }
                let shown = live.shown(event);
                tell(live, on_event, shown)?;
            }
            let completed = match live.protocol.completed(&v) {
                // OMP reports a turn that was stopped as one that failed.
                Err(_) if interrupted => true,
                // Or one whose question the person dismissed.
                Err(_) if live.turn.as_mut().is_some_and(|turn| turn.gave_up(&v)) => true,
                completed => completed?,
            };
            if completed {
                if let Some(turn) = &mut live.turn {
                    // A message can still have come in.
                    turn.settle();
                    continue;
                }
                if live.text.is_empty()
                    && let Some(text) = v["result"].as_str()
                {
                    live.text = aidex_events::redact_text(text).into_owned();
                }
                return Ok(End::Completed);
            }
        }
    }
    /// End a turn: keep what it leaves, and stop its tree unless the process
    /// can wait for the next one.
    fn finish(&self, mut live: Live) -> RuntimeResponse {
        let rests = live.can_rest();
        if !rests {
            live.transport.stop();
        }
        if let Some(turn) = &mut live.turn {
            turn.stopped();
        }
        if let Some(omp) = &mut live.omp {
            omp.referenced = true;
            if !rests {
                omp.close();
            }
        }
        // What the harness continues after a turn that was interrupted.
        let earlier = self.reference(&live.protocol, &live.evidence);
        // The vendor's work already ran: a snapshot that cannot be saved
        // leaves the turn completed with a reference that is not resumable.
        self.refresh_snapshot(&mut live);
        live.responded();
        live.keep_credential();
        if let Some(sync) = &live.credential {
            sync.release_lease();
        }
        let reference = self.reference(&live.protocol, &live.evidence);
        // Frames are scrubbed one by one; the assembled text is scrubbed
        // again for a credential split across streamed fragments.
        let text = live.transport.scrub_text(std::mem::take(&mut live.text));
        if rests
            && live.evidence.snapshot_digest.is_some()
            && let Some(turn) = live.turn.take()
        {
            work(&live.work).cancel = CancelToken::new();
            let reference = if turn.interrupted() {
                earlier
            } else {
                reference.clone()
            };
            turn.rest(live, reference, &self.sessions);
        } else {
            abandon(&mut live);
        }
        RuntimeResponse {
            status: RuntimeStatus::Completed,
            runtime_ref: Some(reference),
            message: Some(aidex_providers::ChatMessage::assistant(text)),
        }
    }
    /// Run one turn. With a `conversation` its process can be one that is open
    /// already, and it stays open afterwards.
    pub(crate) fn run(
        &self,
        r: &RuntimeRequest,
        on_event: &mut dyn FnMut(&RuntimeEvent) -> RuntimeControl,
        cancel: &CancelToken,
        conversation: Option<&Arc<omp::Conversation>>,
    ) -> Result<RuntimeResponse, RuntimeError> {
        self.validate(r)?;
        let open = (self.network)();
        let live = if r.operation == RuntimeOperation::Approval {
            let mut guard = self.live.lock().unwrap_or_else(PoisonError::into_inner);
            let live = guard.get(&r.run_id).ok_or_else(|| {
                error(
                    "approval_expired",
                    "Native approval process is no longer live; resume explicitly",
                )
            })?;
            let pending = live.pending.as_ref().ok_or_else(|| {
                error("approval_expired", "No live native request awaits approval")
            })?;
            let decision = r
                .approvals
                .iter()
                .find(|d| d.request_id == pending.request_id)
                .ok_or_else(|| {
                    error(
                        "approval_mismatch",
                        "Approval must match exact native request ID",
                    )
                })?;
            if decision.runtime_ref != pending.reference
                || decision.fingerprint != pending.fingerprint
                || r.runtime_ref != Some(self.reference(&live.protocol, &live.evidence))
                || live.evidence.session_id != r.session_id
            {
                return Err(error(
                    "approval_mismatch",
                    "Approval fingerprint or native reference does not match live request",
                ));
            }
            let waiting = Self::waiting(live, open);
            let mut live = guard.remove(&r.run_id).unwrap();
            // Release the live map first: stopping a launch waits for its
            // native tree to be reaped.
            drop(guard);
            if !waiting {
                abandon(&mut live);
                return Err(if open {
                    error("approval_expired", "Native approval process has ended")
                } else {
                    error("offline_refused", PAUSED)
                });
            }
            // The decision continues under the credential the request was made with.
            if let Err(e) =
                live.evidence
                    .credential_binding
                    .verify(&self.config.auth, &self.state, &self.auth)
            {
                abandon(&mut live);
                return Err(e);
            }
            let pending = live.pending.take().unwrap();
            let answer = if decision.approved {
                pending.allow
            } else {
                pending.deny
            };
            if let Err(e) = live.transport.send(answer) {
                abandon(&mut live);
                return Err(e);
            }
            if let Some(turn) = &live.turn {
                turn.runs(&live.protocol.omp);
            }
            live
        } else {
            // A launch still parked for this run is released when it no longer
            // waits (its tree ended, its cancellation stopped or the gate
            // closed), and an explicit `Resume` of the run supersedes one that
            // still waits: it continues from the paused reference instead. A
            // `Start` never replaces a waiting launch.
            let resume = r.operation == RuntimeOperation::Resume;
            if let Some(mut stale) = take_parked(&self.live, &r.run_id, |live| {
                resume || !Self::waiting(live, open)
            }) {
                abandon(&mut stale);
            }
            if self
                .live
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .contains_key(&r.run_id)
            {
                return Err(error(
                    "runtime_busy",
                    "Native run already waits for approval",
                ));
            }
            let turn = match conversation {
                Some(conversation) => Some(Box::new(conversation.begin(&r.run_id, cancel)?)),
                None => None,
            };
            let woken = match turn {
                Some(turn) => match self.wake(r, cancel, turn, on_event) {
                    Ok(live) => Ok(live?),
                    Err(turn) => Err(Some(turn)),
                },
                None => Err(None),
            };
            match woken {
                Ok(live) => live,
                Err(turn) => {
                    if turn.is_some() {
                        self.sessions.make_room();
                    }
                    let live = self.launch(r, cancel, true, turn, Some(on_event))?;
                    if live.scope.trusted && live.scope.permission != PermissionMode::FullAccess {
                        on_event(&RuntimeEvent::Notice {
                            level: aidex_events::NoticeLevel::Info,
                            message: SUBAGENTS.into(),
                            source: None,
                        });
                    }
                    live
                }
            }
        };
        self.drive(live, r, on_event, cancel)
    }
    pub(crate) fn discover_models(
        &self,
        r: &RuntimeRequest,
    ) -> Result<Vec<crate::RuntimeModel>, RuntimeError> {
        // Checked before the time starts: the first check reads the whole
        // program, which takes a while on a slow drive.
        if (self.network)() {
            self.program()?;
        }
        // Start no turn: protocol initialization and model/list cannot invoke model tools.
        let cancel = CancelToken::new().with_timeout(probe_limit(self.config.driver));
        let mut probe = r.clone();
        probe.messages.clear();
        let mut live = self.launch_probe(&probe, &cancel)?;
        let result = live.protocol.models(&mut live.transport, &cancel);
        // The CLI may refresh its credential while it starts.
        abandon(&mut live);
        result
    }
    fn launch_probe(&self, r: &RuntimeRequest, cancel: &CancelToken) -> Result<Live, RuntimeError> {
        self.launch(r, cancel, false, None, None)
    }
}
/// The program a runtime starts and where it was found. Only OMP is looked
/// for; every other runtime names its program, on the drive if the path is
/// relative.
pub(crate) fn executable(
    config: &RuntimeConfig,
    drive: &Path,
    bundle: Option<&dyn omp::BundledOmp>,
) -> Option<(PathBuf, omp::ExecutableSource)> {
    if config.driver == Driver::Omp {
        let variable = |name: &str| std::env::var_os(name);
        return omp::find_omp(&config.executable, drive, variable, bundle);
    }
    let named = drive.join(&config.executable);
    Some((named, omp::ExecutableSource::Configured))
}
/// What to do about an OMP that was not found.
pub(crate) fn missing_omp(executable: &str) -> &'static str {
    if executable == omp::BUNDLED_OMP {
        "This copy of AiDEX came without OMP. Install OMP on this computer and enter omp as the program, or use a copy of AiDEX that has it."
    } else {
        "OMP was not found on this computer. Install it, or enter where it is."
    }
}
fn is_approval_request(v: &Value) -> bool {
    v.get("id").is_some()
        && matches!(
            v["method"].as_str().unwrap_or(""),
            "item/commandExecution/requestApproval"
                | "item/fileChange/requestApproval"
                | "session/request_permission"
                | "approval/request"
        )
}
impl RuntimeExecutor for ExternalRuntime {
    fn descriptor(&self) -> RuntimeDescriptor {
        let info = self.config.driver.info();
        RuntimeDescriptor {
            id: self.config.id.clone(),
            name: info.name,
            modes: info.modes,
            permission_modes: info.permission_modes,
            supports_resume: self.resumable(),
            supports_approvals: !matches!(
                self.config.driver,
                Driver::Pi | Driver::ClaudeCode | Driver::Cursor | Driver::Muse
            ),
        }
    }
    fn validate(&self, r: &RuntimeRequest) -> Result<(), RuntimeError> {
        if self.state.login_pending(&self.config.id)? {
            return Err(error(
                "auth_pending",
                "Complete or cancel the pending official login before starting a native turn",
            ));
        }
        if !self.config.enabled {
            return Err(error("runtime_disabled", "Runtime is disabled"));
        }
        if self.config.driver == Driver::Omp {
            // It can have been saved before AiDEX refused some of them.
            omp::check_arguments(&self.config.argv)?;
        }
        if r.mode != Mode::Agent {
            return Err(error(
                "mode_unsupported",
                "This runtime currently supports agent mode only",
            ));
        }
        if !self
            .config
            .driver
            .info()
            .permission_modes
            .contains(&r.permission_mode)
        {
            return Err(error(
                "scope_unsupported",
                "Verified confinement is unavailable; select explicit full access",
            ));
        }
        if r.workspace
            .as_ref()
            .is_none_or(|w| !PathBuf::from(&w.root).is_dir())
        {
            return Err(error(
                "workspace_required",
                "A selected existing workspace is required",
            ));
        }
        if r.max_steps == 0
            || r.max_steps > 128
            || r.max_tokens == 0
            || r.max_tokens > 32768
            || r.instructions.len() > 32768
            || r.messages.iter().map(|m| m.content.len()).sum::<usize>() > 1024 * 1024
        {
            return Err(error("invalid_request", "Runtime request bounds exceeded"));
        }
        if r.operation == RuntimeOperation::Resume && !self.resumable() {
            return Err(error(
                "resume_unsupported",
                "Pi native session restore is not implemented",
            ));
        }
        Ok(())
    }
    fn execute(
        &self,
        r: &RuntimeRequest,
        on_event: &mut dyn FnMut(&RuntimeEvent) -> RuntimeControl,
        cancel: &CancelToken,
    ) -> Result<RuntimeResponse, RuntimeError> {
        self.run(r, on_event, cancel, None)
    }
    fn capabilities(&self) -> RuntimeCapabilities {
        if self.config.driver == Driver::Omp {
            omp::capabilities(&self.commands())
        } else {
            RuntimeCapabilities::default()
        }
    }
    fn commands(&self) -> Vec<RuntimeCommand> {
        self.sessions.commands(&self.config.id)
    }
    fn fork(&self, runtime_ref: &Value, session_id: &str) -> Result<Value, RuntimeError> {
        if self.config.driver != Driver::Omp {
            return Err(RuntimeError::unsupported("copying a conversation"));
        }
        let given = |key: &str| runtime_ref[key].as_str().filter(|text| !text.is_empty());
        let (Some(source), Some(branch), Some(saved)) = (
            given("session_id"),
            given("native_branch_id").filter(|branch| branch.len() <= 128),
            given("snapshot_digest"),
        ) else {
            return Err(resume_unavailable("A native session reference is required"));
        };
        let snapshot = |session: &str| branch_snapshot(&self.config.id, session, branch);
        let (from, to) = (snapshot(source), snapshot(session_id));
        if runtime_ref["runtime_id"] != self.config.id || runtime_ref["snapshot_id"] != from {
            return Err(resume_unavailable(
                "Native reference does not match this runtime or session",
            ));
        }
        let conversation = self.sessions.conversation(&self.config.id, source);
        let _held = conversation.hold()?;
        let home = omp::Home::of(&self.state.root, &self.config.id);
        let (id, digest) = home.fork(&from, saved, &to)?;
        // The credential and the account are checked when it is continued.
        let mut reference = runtime_ref.clone();
        reference["session_id"] = json!(session_id);
        reference["snapshot_id"] = json!(to);
        reference["snapshot_digest"] = json!(digest);
        reference["native_session_id"] = json!(id);
        reference["native_turn_id"] = Value::Null;
        Ok(reference)
    }
    fn open_session(&self, r: &RuntimeRequest) -> Result<SharedRuntimeSession, RuntimeError> {
        if self.config.driver != Driver::Omp {
            return Err(RuntimeError::unsupported("open sessions"));
        }
        self.validate(r)?;
        Ok(Arc::new(omp::OpenSession::new(self.clone(), &r.session_id)))
    }
    fn release(&self, run_id: &str) {
        self.release_run(run_id);
    }
    /// A launch parked for `run_id` whose request is still open and whose
    /// tree still runs (not ended by its idle limit, a crash, a cancel or
    /// the closed gate): what an `Approval` continuation needs.
    fn awaits_decision(&self, run_id: &str) -> bool {
        let open = (self.network)();
        self.live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(run_id)
            .is_some_and(|live| live.pending.is_some() && Self::waiting(live, open))
    }
    fn forget(&self, runtime_ref: &Value) {
        self.forget_snapshot(runtime_ref);
    }
}
fn sanitize_json(v: Value) -> Value {
    match v {
        Value::String(s) => Value::String(aidex_events::redact_text(&s).into_owned()),
        Value::Array(a) => Value::Array(a.into_iter().map(sanitize_json).collect()),
        Value::Object(m) => {
            Value::Object(m.into_iter().map(|(k, v)| (k, sanitize_json(v))).collect())
        }
        v => v,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_program_that_hangs_holds_a_status_check_no_longer_than_it_needs() {
        for driver in Driver::ALL {
            let short = probe_limit(driver) <= Duration::from_secs(15);
            assert_eq!(short, driver != Driver::Omp, "{driver:?}");
        }
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;
    #[test]
    #[ignore = "requires explicit installed Codex path; isolated auth-free command/exec probe, no inference"]
    fn installed_codex_control_plane_and_vendor_scope_probe() {
        let executable = std::env::var("AIDEX_TEST_CODEX").expect("explicit Codex path required");
        let root = tempfile::tempdir().unwrap();
        let work = root.path().join("work");
        std::fs::create_dir(&work).unwrap();
        let outside = root.path().join("outside.txt");
        let vault = Arc::new(
            aidex_vault::VaultService::open(
                root.path().join("vault"),
                aidex_vault::VaultServiceConfig {
                    kdf: aidex_vault::KdfParams::new(8, 1, 1).unwrap(),
                    ..Default::default()
                },
            )
            .unwrap(),
        );
        vault
            .init(
                &aidex_vault::SecretString::from("strong protocol probe passphrase".to_owned()),
                false,
            )
            .unwrap();
        let state = Arc::new(State::new(root.path().join("private"), vault.clone()).unwrap());
        let config = RuntimeConfig {
            id: "probe".into(),
            driver: Driver::Codex,
            executable,
            argv: vec![],
            profile: None,
            enabled: true,
            auth: RuntimeAuth::None,
        };
        // A launch checks the runtime is still configured as it was made.
        let configs = Arc::new(Configs::new(state.clone()));
        configs.write(std::slice::from_ref(&config)).unwrap();
        let runtime = ExternalRuntime::new(
            config,
            state,
            configs,
            Arc::new(AuthService::new(vault).unwrap()),
            Sandbox::locate(),
            Arc::new(|| true),
            crate::transport::IDLE_LIMIT,
        );
        let r = RuntimeRequest {
            session_id: "probe".into(),
            run_id: "probe".into(),
            parent_run_id: None,
            operation: RuntimeOperation::Start,
            mode: Mode::Agent,
            workspace: Some(RuntimeWorkspace {
                workspace_id: "probe".into(),
                root: work.to_string_lossy().into_owned(),
            }),
            permission_mode: PermissionMode::FullAccess,
            instructions: String::new(),
            model: None,
            messages: vec![],
            max_steps: 1,
            max_tokens: 1,
            runtime_ref: None,
            approvals: vec![],
        };
        let mut confined = r.clone();
        confined.permission_mode = PermissionMode::Supervised;
        assert_eq!(
            runtime.validate(&confined).unwrap_err().code,
            "scope_unsupported"
        );
        assert!(
            !runtime
                .descriptor()
                .permission_modes
                .contains(&PermissionMode::Supervised)
        );
        let cancel = CancelToken::new().with_timeout(Duration::from_secs(30));
        let mut live = runtime.launch_probe(&r, &cancel).unwrap();
        let catalog = live.protocol.models(&mut live.transport, &cancel).unwrap();
        assert!(!catalog.is_empty());
        let script = format!(
            "[System.IO.File]::WriteAllText('{}','probe')",
            outside.to_string_lossy().replace('\'', "''")
        );
        let command = if cfg!(windows) {
            vec![
                "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe".to_owned(),
                "-NoProfile".into(),
                "-NonInteractive".into(),
                "-Command".into(),
                script,
            ]
        } else {
            vec![
                "/bin/sh".into(),
                "-c".into(),
                format!("printf probe > '{}'", outside.display()),
            ]
        };
        let result=live.protocol.call(&mut live.transport,"command/exec",json!({"command":command,"cwd":work,"sandboxPolicy":{"type":"workspaceWrite","writableRoots":[work],"networkAccess":false},"timeoutMs":5000}),&cancel);
        println!(
            "Vendor command sandbox result: {}. Outside file created: {}",
            if result.is_ok() {
                "response"
            } else {
                "refused"
            },
            outside.exists()
        );
        // Record vendor behavior, while the production adapter fails validation
        // before launching any request that relies on this unverified boundary.
        assert_eq!(
            runtime.validate(&confined).unwrap_err().code,
            "scope_unsupported"
        );
        live.transport.stop();
        // An actual encrypted native-home snapshot of the installed CLI's home
        // (its regenerated `.tmp` excluded) stays within the recovery bounds.
        runtime
            .state
            .snapshot_native("probe.sealed", &live.home(), runtime.capture())
            .unwrap();
        assert!(runtime.sandbox.registry().is_empty());
    }
}
