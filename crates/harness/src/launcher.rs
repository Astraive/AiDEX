//! Sandbox-backed process trees; production never launches directly.
//!
//! Each launch publishes `process.started`, live `process.output` chunks
//! about every 100 ms, and `process.exited` to the call's event sink. Output
//! is published only up to the last complete line, and never from the start
//! of a private-key block whose end line has not arrived, so a credential
//! split across pipe reads is redacted as one value. The complete output
//! stays in the tool result.
use aidex_core::EntityId;
use aidex_events::{EventKind, EventScope, EventSink, ProcessStream};
use aidex_sandbox::{
    BackendCapabilities, CommandSpec, Mount, NetworkMode, Requirement, ResourceLimits, Sandbox,
    SandboxLevel, SandboxRequest,
};
use aidex_tools::{
    CancelToken, LaunchError, LaunchOutcome, LaunchRequest, PlanFingerprint, ProcessLauncher,
    sandbox_can_contain,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// How often captured output is published while a process runs.
const OUTPUT_INTERVAL: Duration = Duration::from_millis(100);
/// Largest `process.output` chunk, in bytes.
const MAX_CHUNK: usize = 8 * 1024;
/// Most live processes one tool call may have, where the host can bound them.
const MAX_PROCESSES: u32 = 64;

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

/// One process call's scratch folder (its `HOME` and temporary files), removed
/// when dropped: after the process ended, and also when it never started.
struct CallScratch(PathBuf);
impl Drop for CallScratch {
    fn drop(&mut self) {
        remove_tree(&self.0);
    }
}

/// Remove `path` and everything in it, never following links. A tool can leave
/// read-only entries behind (package caches do), so those are opened up and the
/// removal tried once more. What still cannot be removed (the drive is gone, a
/// file is held open, or folders nest deeper than the process may hold open at
/// once) is left for the sweep at the next start, which tries again.
///
/// The removal itself is left to `remove_dir_all`, which keeps to the tree even
/// when an entry is replaced by a link while it runs.
pub(crate) fn remove_tree(path: &Path) {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return;
    };
    if !metadata.is_dir() {
        let _ = std::fs::remove_file(path);
    } else if std::fs::remove_dir_all(path).is_err() {
        make_writable(path);
        let _ = std::fs::remove_dir_all(path);
    }
}

fn make_writable(path: &Path) {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return;
    };
    if metadata.file_type().is_symlink() {
        return;
    }
    let mut permissions = metadata.permissions();
    #[cfg(unix)]
    if metadata.is_dir() {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(permissions.mode() | 0o700);
        let _ = std::fs::set_permissions(path, permissions);
    }
    // On Windows this only clears the read-only attribute; the lint is about
    // Unix, where it would make the entry writable by everyone.
    #[cfg(windows)]
    #[allow(clippy::permissions_set_readonly_false)]
    {
        permissions.set_readonly(false);
        let _ = std::fs::set_permissions(path, permissions);
    }
    if metadata.is_dir()
        && let Ok(entries) = std::fs::read_dir(path)
    {
        for entry in entries.flatten() {
            make_writable(&entry.path());
        }
    }
}

/// Remove each of `leftovers`, starting no further one once `stop` is set.
fn remove_each(leftovers: &[PathBuf], stop: &AtomicBool) {
    for path in leftovers {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        remove_tree(path);
    }
}

/// Removes the scratch folders an earlier run left behind, on its own thread:
/// there can be many files and a slow drive, and nothing waits for them.
/// Dropping it ends the removal after the folder in hand, without waiting for
/// that one; what is left goes at the next start.
#[must_use = "dropping it stops the removal"]
pub struct ScratchSweep {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ScratchSweep {
    /// Remove `leftovers`. Only these: folders made later are not touched.
    pub(crate) fn start(leftovers: Vec<PathBuf>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        // Without a thread the folders stay for the next start.
        let thread = std::thread::Builder::new()
            .name("aidex-scratch-sweep".into())
            .spawn(move || remove_each(&leftovers, &stopped))
            .ok();
        Self { stop, thread }
    }

    /// Wait until the removal has finished.
    pub fn wait(mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for ScratchSweep {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

pub(crate) struct NativeLauncher {
    sandbox: Sandbox,
    scratch: PathBuf,
    fingerprint: PlanFingerprint,
    level: SandboxLevel,
    events: Arc<dyn EventSink>,
    scope: EventScope,
}
impl NativeLauncher {
    pub fn new(
        sandbox: Sandbox,
        scratch: PathBuf,
        fingerprint: PlanFingerprint,
        level: SandboxLevel,
        events: Arc<dyn EventSink>,
        scope: EventScope,
    ) -> Self {
        Self {
            sandbox,
            scratch,
            fingerprint,
            level,
            events,
            scope,
        }
    }

    /// The isolation `r` runs at. Git plans run repository-configured programs, so
    /// they are restricted in every permission mode and in desktop inspection (on a host
    /// that cannot do that, the tool refuses such repositories and asks for no more).
    fn level_for(&self, r: &LaunchRequest) -> SandboxLevel {
        self.level.max(r.minimum_level())
    }

    /// Publish the part of `bytes` after `offset` that is safe to show now
    /// (everything when `flush`, at exit) and advance `offset` past it.
    fn stream_output(
        &self,
        process_id: &EntityId,
        stream: ProcessStream,
        bytes: &[u8],
        offset: &mut usize,
        flush: bool,
    ) {
        let Some(pending) = bytes.get(*offset..).filter(|pending| !pending.is_empty()) else {
            return;
        };
        let end = if flush {
            pending.len()
        } else {
            publishable(pending)
        };
        if end == 0 {
            return;
        }
        let text = String::from_utf8_lossy(&pending[..end]);
        let redacted = aidex_events::redact_text(&text);
        let mut rest = redacted.as_ref();
        while !rest.is_empty() {
            let chunk = crate::untrusted::bounded(rest, MAX_CHUNK);
            // A first character longer than the chunk cannot happen (UTF-8
            // characters are at most four bytes), but never loop on it.
            let chunk = if chunk.is_empty() { rest } else { chunk };
            rest = &rest[chunk.len()..];
            let _ = self.events.emit(
                self.scope.clone(),
                EventKind::ProcessOutput {
                    process_id: process_id.clone(),
                    stream,
                    chunk: chunk.to_owned(),
                },
            );
        }
        *offset += end;
    }

    /// Publish both streams of `output`.
    fn stream_both(
        &self,
        process_id: &EntityId,
        output: &aidex_sandbox::CapturedOutput,
        offsets: &mut [usize; 2],
        flush: bool,
    ) {
        let [stdout, stderr] = offsets;
        self.stream_output(
            process_id,
            ProcessStream::Stdout,
            &output.stdout.bytes,
            stdout,
            flush,
        );
        self.stream_output(
            process_id,
            ProcessStream::Stderr,
            &output.stderr.bytes,
            stderr,
            flush,
        );
    }
}

/// How many leading bytes of `pending` may be published before the process
/// exits: whole lines only, ending before the first private-key block that
/// has no end line yet.
fn publishable(pending: &[u8]) -> usize {
    const BEGIN: &[u8] = b"-----BEGIN ";
    const DASHES: &[u8] = b"-----";
    let lines = pending
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |index| index + 1);
    let complete = &pending[..lines];
    let mut from = 0;
    while let Some(start) = find(complete, from, BEGIN) {
        let label_start = start + BEGIN.len();
        // `complete` ends with a newline, so every header line has an end.
        let line_end = find(complete, label_start, b"\n").unwrap_or(complete.len());
        let Some(label_end) = find(&complete[..line_end], label_start, DASHES) else {
            from = label_start;
            continue;
        };
        let label = &complete[label_start..label_end];
        let after = label_end + DASHES.len();
        if !label.windows(11).any(|window| window == b"PRIVATE KEY") {
            from = label_start;
            continue;
        }
        let footer = [b"-----END ".as_slice(), label, DASHES].concat();
        match find(complete, after, &footer) {
            Some(end) => from = end + footer.len(),
            None => return start,
        }
    }
    lines
}

/// Position of `needle` in `haystack` at or after `from`.
fn find(haystack: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|at| from + at)
}

fn event_level(level: SandboxLevel) -> aidex_events::SandboxLevel {
    match level {
        SandboxLevel::Direct => aidex_events::SandboxLevel::Direct,
        SandboxLevel::Brokered => aidex_events::SandboxLevel::Brokered,
        SandboxLevel::Restricted => aidex_events::SandboxLevel::Restricted,
        SandboxLevel::Ephemeral => aidex_events::SandboxLevel::Ephemeral,
    }
}

impl ProcessLauncher for NativeLauncher {
    fn can_contain(&self) -> bool {
        sandbox_can_contain(&self.sandbox)
    }

    fn launch(
        &self,
        r: &LaunchRequest,
        cancel: &CancelToken,
    ) -> Result<LaunchOutcome, LaunchError> {
        if r.plan_fingerprint() != self.fingerprint {
            return Err(LaunchError::Denied(
                "process plan fingerprint mismatch".into(),
            ));
        }
        let level = self.level_for(r);
        let scratch = self.scratch.join(r.call_id().as_str());
        std::fs::create_dir_all(&scratch).map_err(|e| LaunchError::Io(e.to_string()))?;
        // Declared before the process, so it is dropped after it.
        let _cleanup = CallScratch(scratch.clone());
        let mut request = SandboxRequest::new(level, r.cwd(), &scratch)
            .with_mount(Mount {
                host_path: r.workspace_root().clone(),
                access: r.workspace_access(),
            })
            .with_network(if level == SandboxLevel::Brokered {
                NetworkMode::Unrestricted
            } else {
                NetworkMode::Offline
            });
        request.limits = ResourceLimits {
            max_processes: process_limit(self.sandbox.capabilities()),
            max_memory_bytes: None,
            max_cpu_time: None,
            wall_timeout: Some(r.timeout()),
            max_output_bytes: r.max_output_bytes(),
        };
        request.env = r.env().to_vec();
        let plan = self
            .sandbox
            .negotiate(&request)
            .map_err(LaunchError::Sandbox)?;
        let program = plan
            .resolve_program(r.program())
            .map_err(LaunchError::Sandbox)?;
        let process = self
            .sandbox
            .spawn(
                &plan,
                CommandSpec {
                    program,
                    args: r.args().to_vec(),
                    stdin: r.stdin().map(|b| b.to_vec()),
                },
            )
            .map_err(LaunchError::Sandbox)?;
        // The command line is in the encrypted tool plan; the event names
        // only the process.
        let _ = self.events.emit(
            self.scope.clone(),
            EventKind::ProcessStarted {
                process_id: process.id().clone(),
                command_summary: "native tool process".into(),
                sandbox_level: event_level(level),
            },
        );
        let publish = !r.private_output();
        let mut offsets = [0; 2];
        let mut last_output = Instant::now();
        loop {
            if cancel.is_cancelled() {
                process.kill_tree().map_err(LaunchError::Sandbox)?;
            }
            if let Some(status) = process
                .wait_timeout(Duration::from_millis(20))
                .map_err(LaunchError::Sandbox)?
            {
                let output = process.take_output();
                if publish {
                    self.stream_both(process.id(), &output, &mut offsets, true);
                }
                let _ = self.events.emit(
                    self.scope.clone(),
                    EventKind::ProcessExited {
                        process_id: process.id().clone(),
                        exit_code: status.code,
                        signal: status.signal,
                    },
                );
                return Ok(LaunchOutcome {
                    process_id: Some(process.id().clone()),
                    sandbox_level: level,
                    status,
                    output,
                });
            }
            if publish && last_output.elapsed() >= OUTPUT_INTERVAL {
                last_output = Instant::now();
                self.stream_both(process.id(), &process.output_so_far(), &mut offsets, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aidex_sandbox::{BackendKind, Capability, Enforcement, HelperStatus};

    fn launcher(events: Arc<aidex_events::MemoryEventSink>) -> NativeLauncher {
        NativeLauncher::new(
            Sandbox::locate(),
            PathBuf::new(),
            PlanFingerprint::from_bytes([0; 32]),
            SandboxLevel::Brokered,
            events,
            EventScope::global(),
        )
    }

    #[test]
    fn contained_plans_are_restricted_whatever_level_was_chosen() {
        let workspace = tempfile::tempdir().unwrap();
        std::fs::create_dir(workspace.path().join(".git")).unwrap();
        let events = Arc::new(aidex_events::MemoryEventSink::new());
        let context = aidex_tools::ToolContext::new(
            EntityId::new("session").unwrap(),
            EntityId::new("workspace").unwrap(),
            EntityId::new("call").unwrap(),
            Arc::new(aidex_workspace::ConfinedRoot::new(workspace.path()).unwrap()),
            events.clone(),
        );
        let level = |tool: &str, input: serde_json::Value| {
            let plan = aidex_tools::ToolRegistry::with_builtin_tools()
                .plan(&context, &aidex_tools::ToolId::new(tool).unwrap(), input)
                .unwrap();
            let issuer = aidex_tools::PermitIssuer::ReadOnly;
            let permit = aidex_tools::ExecutionPermit::for_plan(&plan, issuer);
            let request = LaunchRequest::new(&context, &plan, &permit, "git", vec![]).unwrap();
            launcher(events.clone()).level_for(&request)
        };
        for tool in ["git.status", "git.diff", "git.log", "git.branch"] {
            let input = serde_json::json!({});
            assert_eq!(level(tool, input), SandboxLevel::Restricted, "{tool}");
        }
        let push = serde_json::json!({"branch": "main"});
        assert_eq!(level("git.push", push), SandboxLevel::Brokered);
    }

    fn published(events: &aidex_events::MemoryEventSink) -> String {
        events
            .events()
            .iter()
            .filter_map(|event| match &event.event {
                EventKind::ProcessOutput { chunk, .. } => Some(chunk.as_str()),
                _ => None,
            })
            .collect()
    }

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

    #[test]
    fn live_output_waits_for_complete_line_before_redacting_split_credentials() {
        let events = Arc::new(aidex_events::MemoryEventSink::new());
        let launcher = launcher(events.clone());
        let id = EntityId::new("process_fixture").unwrap();
        let mut offset = 0;
        launcher.stream_output(
            &id,
            ProcessStream::Stdout,
            b"Authorization: Bearer fixture",
            &mut offset,
            false,
        );
        assert!(events.is_empty(), "an incomplete line is held");
        assert_eq!(offset, 0);
        let line = b"Authorization: Bearer fixture-secret-value\n";
        launcher.stream_output(&id, ProcessStream::Stdout, line, &mut offset, false);
        assert!(!events.is_empty());
        assert!(!published(&events).contains("fixture-secret-value"));
        assert_eq!(offset, line.len());
        // Later output continues after what was published.
        let more = [line.as_slice(), b"build ok\npartial"].concat();
        launcher.stream_output(&id, ProcessStream::Stdout, &more, &mut offset, false);
        assert!(published(&events).ends_with("build ok\n"));
        launcher.stream_output(&id, ProcessStream::Stdout, &more, &mut offset, true);
        assert!(published(&events).ends_with("build ok\npartial"));
        assert_eq!(offset, more.len());
    }

    #[test]
    fn live_output_keeps_private_key_blocks_together_across_lines() {
        let events = Arc::new(aidex_events::MemoryEventSink::new());
        let launcher = launcher(events.clone());
        let id = EntityId::new("process_fixture").unwrap();
        let mut offset = 0;
        let header = b"before\n-----BEGIN PRIVATE KEY-----\n".as_slice();
        launcher.stream_output(&id, ProcessStream::Stdout, header, &mut offset, false);
        assert_eq!(published(&events), "before\n", "the block start is held");
        let body = [header, b"cHJpdmF0ZS1rZXktcGF5bG9hZA==\n"].concat();
        launcher.stream_output(&id, ProcessStream::Stdout, &body, &mut offset, false);
        assert!(!published(&events).contains("cHJpdmF0ZS1rZXktcGF5bG9hZA=="));
        let block = [body.as_slice(), b"-----END PRIVATE KEY-----\nafter\n"].concat();
        launcher.stream_output(&id, ProcessStream::Stdout, &block, &mut offset, false);
        let text = published(&events);
        assert!(!text.contains("cHJpdmF0ZS1rZXktcGF5bG9hZA=="));
        assert!(text.contains(aidex_events::redact::REDACTED) && text.ends_with("after\n"));
        assert_eq!(offset, block.len());
        // Other PEM blocks (certificates) are not held.
        assert_eq!(
            publishable(b"-----BEGIN CERTIFICATE-----\nAAAA\n"),
            b"-----BEGIN CERTIFICATE-----\nAAAA\n".len()
        );
    }

    #[test]
    fn a_removal_told_to_stop_leaves_the_rest() {
        let folder = tempfile::tempdir().unwrap();
        let left = folder.path().join("call_left");
        std::fs::create_dir(&left).unwrap();
        std::fs::write(left.join("file"), "old").unwrap();
        let leftovers = [left.clone()];
        remove_each(&leftovers, &AtomicBool::new(true));
        assert!(left.join("file").is_file());
        remove_each(&leftovers, &AtomicBool::new(false));
        assert!(!left.exists());
    }
}
