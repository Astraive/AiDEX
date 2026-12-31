//! The broker's [`ProcessLauncher`]: every tool process runs through
//! `aidex-sandbox` at the level the policy decision demands, and only for plans the
//! broker permitted.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use aidex_core::EntityId;
use aidex_events::{EventKind, EventScope, EventSink};
use aidex_sandbox::{
    BackendCapabilities, CommandSpec, EnforcementPlan, Mount, MountAccess, NetworkMode,
    Requirement, ResourceLimits, Sandbox, SandboxError, SandboxLevel, SandboxRequest,
};
use aidex_tools::{
    CancelToken, LaunchError, LaunchOutcome, LaunchRequest, PlanFingerprint, ProcessLauncher,
    sandbox_can_contain,
};

use crate::{
    audit::events_level,
    output::stream,
    scratch::CallScratch,
    secrets::{IssuedSecret, Secrets},
};

/// How often a running process is polled for exit and cancellation.
const POLL: Duration = Duration::from_millis(20);
/// How often captured output is forwarded as live `process.output` events.
const OUTPUT_INTERVAL: Duration = Duration::from_millis(100);
/// Most live processes one call of a conversation may have, where the host can bound
/// them.
const MAX_PROCESSES: u32 = 64;

/// What the broker permitted for one plan.
#[derive(Clone)]
pub(crate) struct LaunchGrant {
    pub session_id: EntityId,
    pub workspace_id: EntityId,
    /// Minimum isolation; launches never run weaker.
    pub level: SandboxLevel,
    /// Secret handles resolved into the environment at launch.
    pub secrets: Vec<IssuedSecret>,
    /// The call belongs to a conversation ([`crate::Conversation`]): confined processes
    /// never get a network, and their number is capped.
    pub conversation: bool,
    /// Where the call's `sandbox.*` and `process.*` events go.
    pub events: Arc<dyn EventSink>,
}

/// The process cap to request on this host. It guards against runaway forks; it is
/// not an isolation boundary, so a host that cannot apply it (macOS, Linux as root,
/// or Linux without unprivileged user namespaces) runs the tool without it instead
/// of refusing every process. The capability report states the gap. The timeout
/// still ends the process tree, with the limits the sandbox README lists.
fn process_limit(host: &BackendCapabilities) -> Option<u32> {
    host.enforcement(Requirement::ProcessCountLimit)
        .satisfies(Requirement::ProcessCountLimit)
        .then_some(MAX_PROCESSES)
}

/// Whether a confined process gets the network its plan needs. One of a conversation never
/// does, so a host that cannot take the network away cannot run it: the check before an
/// approval and the launch after it must agree on that.
pub(crate) fn gets_network(needs_network: bool, conversation: bool) -> bool {
    needs_network && !conversation
}

/// Network mode for a launch: `normal` (governed by broker policy) when the tool
/// needs the network, or at `brokered` level where the OS applies no network
/// restriction by definition; `offline` (OS-enforced denial, fail closed where the
/// host cannot deny) at `restricted` and above.
pub(crate) fn network_mode(level: SandboxLevel, needs_network: bool) -> NetworkMode {
    if needs_network || level < SandboxLevel::Restricted {
        NetworkMode::Normal
    } else {
        NetworkMode::Offline
    }
}

/// Launches tool processes through `aidex-sandbox`. Refuses any launch whose plan
/// fingerprint the broker has not registered (a permit it issued).
pub struct SandboxLauncher {
    sandbox: Sandbox,
    scratch_root: PathBuf,
    secrets: Secrets,
    grants: Mutex<HashMap<PlanFingerprint, LaunchGrant>>,
    /// Launches of conversations under way ([`Self::conversations_ended`]).
    conversations: AtomicUsize,
}

/// Counts one launch of a conversation while it lives.
struct Running<'a>(&'a AtomicUsize);

impl<'a> Running<'a> {
    fn new(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::SeqCst);
        Self(count)
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl std::fmt::Debug for SandboxLauncher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SandboxLauncher")
            .field("helper", &self.sandbox.helper_path())
            .field("scratch_root", &self.scratch_root)
            .field("permits", &self.lock().len())
            .finish_non_exhaustive()
    }
}

/// Removes a launch permit when the call ends.
pub(crate) struct PermitGuard<'a> {
    launcher: &'a SandboxLauncher,
    fingerprint: PlanFingerprint,
}

impl Drop for PermitGuard<'_> {
    fn drop(&mut self) {
        self.launcher.lock().remove(&self.fingerprint);
    }
}

impl SandboxLauncher {
    pub(crate) fn new(sandbox: Sandbox, scratch_root: PathBuf, secrets: Secrets) -> Self {
        Self {
            sandbox,
            scratch_root,
            secrets,
            grants: Mutex::new(HashMap::new()),
            conversations: AtomicUsize::new(0),
        }
    }

    /// Where the scratch folders of calls are made.
    pub(crate) fn scratch_root(&self) -> &Path {
        &self.scratch_root
    }

    /// Wait until no process of a conversation is left, at most `limit`. Their calls
    /// must have been cancelled. `false` when one is still running.
    pub(crate) fn conversations_ended(&self, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        while self.conversations.load(Ordering::SeqCst) > 0 {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(POLL);
        }
        true
    }

    pub fn sandbox(&self) -> &Sandbox {
        &self.sandbox
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<PlanFingerprint, LaunchGrant>> {
        self.grants.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Allow launches for `fingerprint` until the guard drops.
    pub(crate) fn permit(
        &self,
        fingerprint: PlanFingerprint,
        grant: LaunchGrant,
    ) -> PermitGuard<'_> {
        self.lock().insert(fingerprint, grant);
        PermitGuard {
            launcher: self,
            fingerprint,
        }
    }

    /// Withdraw every launch permit (emergency stop). Returns how many were live.
    pub(crate) fn withdraw_all(&self) -> usize {
        let mut grants = self.lock();
        let count = grants.len();
        grants.clear();
        count
    }

    /// The sandbox request for running in `root` at `level`.
    fn request(
        level: SandboxLevel,
        root: &Path,
        cwd: &Path,
        scratch: &Path,
        access: MountAccess,
        needs_network: bool,
        limits: ResourceLimits,
    ) -> SandboxRequest {
        SandboxRequest::new(level, cwd, scratch)
            .with_mount(Mount {
                host_path: root.to_path_buf(),
                access,
            })
            .with_network(network_mode(level, needs_network))
            .with_limits(limits)
    }

    /// Negotiate (without launching) what a tool in `root` would run under, so a
    /// sandbox the host cannot provide denies the call before any approval or effect.
    pub(crate) fn check(
        &self,
        level: SandboxLevel,
        root: &Path,
        access: MountAccess,
        needs_network: bool,
        wall_timeout: Duration,
    ) -> Result<EnforcementPlan, String> {
        let scratch = CallScratch::create(&self.scratch_root)?;
        let limits = ResourceLimits {
            wall_timeout: Some(wall_timeout),
            ..ResourceLimits::default()
        };
        let request = Self::request(
            level,
            root,
            root,
            scratch.path(),
            access,
            needs_network,
            limits,
        );
        self.sandbox
            .negotiate(&request)
            .map_err(|error| error.to_string())
    }

    fn run(
        &self,
        request: &LaunchRequest,
        cancel: &CancelToken,
        grant: &LaunchGrant,
        scratch: &Path,
    ) -> Result<LaunchOutcome, LaunchError> {
        let scope =
            EventScope::session(request.workspace_id().clone(), request.session_id().clone());
        let emit = |event| grant.events.emit(scope.clone(), event).is_ok();
        let level = grant.level.max(request.minimum_level());
        let limits = ResourceLimits {
            wall_timeout: Some(request.timeout()),
            max_output_bytes: request.max_output_bytes(),
            max_processes: grant
                .conversation
                .then(|| process_limit(self.sandbox.capabilities()))
                .flatten(),
            ..ResourceLimits::default()
        };
        let mut sandbox_request = Self::request(
            level,
            request.workspace_root(),
            request.cwd(),
            scratch,
            request.workspace_access(),
            gets_network(request.network(), grant.conversation),
            limits,
        );
        for (name, value) in request.env() {
            sandbox_request = sandbox_request.with_env(name, value);
        }
        // Secret values exist only here, in the request handed to the sandbox.
        let secret_env = self
            .secrets
            .environment(&grant.secrets)
            .map_err(LaunchError::Denied)?;
        for (name, value) in secret_env.0 {
            sandbox_request = sandbox_request.with_env(name, value);
        }
        let plan = match self.sandbox.negotiate(&sandbox_request) {
            Ok(plan) => plan,
            Err(error) => {
                emit(EventKind::SandboxNegotiated {
                    level: events_level(level),
                    enforced: false,
                });
                return Err(LaunchError::Sandbox(error));
            }
        };
        drop(sandbox_request);
        if !emit(EventKind::SandboxNegotiated {
            level: events_level(plan.level),
            enforced: true,
        }) {
            return Err(LaunchError::Denied(
                "sandbox.negotiated could not be recorded".into(),
            ));
        }
        let program = plan
            .resolve_program(request.program())
            .map_err(|error| match error {
                SandboxError::ProgramNotFound(_) => {
                    LaunchError::ProgramNotFound(request.program().to_owned())
                }
                other => LaunchError::Sandbox(other),
            })?;
        let mut command = CommandSpec::new(program).args(request.args().iter().cloned());
        if let Some(stdin) = request.stdin() {
            command = command.stdin(stdin.to_vec());
        }
        let process = self
            .sandbox
            .spawn(&plan, command)
            .map_err(LaunchError::Sandbox)?;
        let process_id = process.id().clone();
        if !emit(EventKind::ProcessStarted {
            process_id: process_id.clone(),
            command_summary: request.display().to_owned(),
            sandbox_level: events_level(plan.level),
        }) {
            let _ = process.kill_tree();
            let _ = process.wait();
            return Err(LaunchError::Denied(
                "process.started could not be recorded; the process was stopped".into(),
            ));
        }
        let publish = !request.private_output();
        let mut streamed = [0; 2];
        let mut last_output = Instant::now();
        let mut kill_requested = false;
        let status = loop {
            match process.wait_timeout(POLL) {
                Ok(Some(status)) => break status,
                Ok(None) => {}
                Err(error) => {
                    let _ = process.kill_tree();
                    return Err(LaunchError::Sandbox(error));
                }
            }
            if cancel.is_stopped() && !kill_requested {
                kill_requested = true;
                let _ = process.kill_tree();
            }
            if publish && last_output.elapsed() >= OUTPUT_INTERVAL {
                last_output = Instant::now();
                let output = process.output_so_far();
                stream(
                    grant.events.as_ref(),
                    &scope,
                    &process_id,
                    &output,
                    &mut streamed,
                    false,
                );
            }
        };
        let output = process.take_output();
        if publish {
            stream(
                grant.events.as_ref(),
                &scope,
                &process_id,
                &output,
                &mut streamed,
                true,
            );
        }
        emit(EventKind::ProcessExited {
            process_id: process_id.clone(),
            exit_code: status.code,
            signal: status.signal,
        });
        Ok(LaunchOutcome {
            process_id: Some(process_id),
            sandbox_level: plan.level,
            status,
            output,
        })
    }
}

impl ProcessLauncher for SandboxLauncher {
    fn can_contain(&self) -> bool {
        sandbox_can_contain(&self.sandbox)
    }

    fn launch(
        &self,
        request: &LaunchRequest,
        cancel: &CancelToken,
    ) -> Result<LaunchOutcome, LaunchError> {
        let grant = self
            .lock()
            .get(&request.plan_fingerprint())
            .cloned()
            .ok_or_else(|| {
                LaunchError::Denied("the broker issued no permit for this plan".into())
            })?;
        if &grant.session_id != request.session_id()
            || &grant.workspace_id != request.workspace_id()
        {
            return Err(LaunchError::Denied(
                "the permit was issued for another session or workspace".into(),
            ));
        }
        let _running = grant
            .conversation
            .then(|| Running::new(&self.conversations));
        let scratch = CallScratch::create(&self.scratch_root).map_err(LaunchError::Io)?;
        self.run(request, cancel, &grant, scratch.path())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aidex_sandbox::{BackendKind, Capability, Enforcement, HelperStatus};

    fn host(enforcement: Enforcement) -> BackendCapabilities {
        BackendCapabilities {
            version: 1,
            backend: BackendKind::Unsupported,
            os: std::env::consts::OS,
            helper: HelperStatus::Missing {
                path: PathBuf::new(),
                reason: "fixture".into(),
            },
            capabilities: vec![Capability {
                requirement: Requirement::ProcessCountLimit,
                enforcement,
                limitations: Vec::new(),
            }],
            max_level: None,
            facts: Vec::new(),
        }
    }

    #[test]
    fn the_process_cap_is_requested_only_where_the_host_can_apply_it() {
        let mechanism = || "fixture".to_string();
        for applied in [
            Enforcement::Enforced {
                mechanism: mechanism(),
            },
            Enforcement::Watchdog {
                mechanism: mechanism(),
                interval_ms: 25,
            },
        ] {
            assert_eq!(process_limit(&host(applied)), Some(MAX_PROCESSES));
        }
        for missing in [
            Enforcement::NotEnforced {
                reason: mechanism(),
            },
            Enforcement::Unavailable {
                reason: mechanism(),
            },
        ] {
            assert_eq!(process_limit(&host(missing)), None);
        }
    }
}
