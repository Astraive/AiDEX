//! Registry of every live managed process, for cancel, daemon shutdown, emergency stop,
//! and drive removal.

use std::{
    collections::BTreeMap,
    panic,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    thread,
    time::{Duration, Instant},
};

use aidex_core::EntityId;
use serde::Serialize;

use crate::{
    SandboxError,
    process::{ExitStatusInfo, KillReason, ProcessShared, StopReason},
};

/// Default time a stop has, from its first kill until every program is confirmed dead.
pub const DEFAULT_TERMINATION_GRACE: Duration = Duration::from_secs(5);

/// A process that could not be confirmed terminated.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TerminationFailure {
    pub id: EntityId,
    pub message: String,
}

/// Outcome of [`ProcessRegistry::terminate_all`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TerminationReport {
    pub reason: StopReason,
    /// Killed by this call, or by another stop while it ran, and nothing of it still runs.
    pub terminated: Vec<EntityId>,
    /// Already finished (or finishing on its own) before this call.
    pub already_exited: Vec<EntityId>,
    /// A program of it still runs after the grace period, or that could not be checked.
    pub failed: Vec<TerminationFailure>,
}

impl TerminationReport {
    /// File how a process ended that ran when it was told to stop.
    fn add(
        &mut self,
        id: &EntityId,
        ended: Option<Result<ExitStatusInfo, SandboxError>>,
        grace: Duration,
    ) {
        let message = match ended {
            // The first reason is kept: a cancelled call may have been a moment earlier.
            Some(Ok(status)) if status.killed_by.is_some() => {
                return self.terminated.push(id.clone());
            }
            Some(Ok(_)) => return self.already_exited.push(id.clone()),
            Some(Err(error)) => error.to_string(),
            None => format!("did not exit within {} ms", grace.as_millis()),
        };
        self.failed.push(TerminationFailure {
            id: id.clone(),
            message,
        });
    }

    /// True when nothing is left running.
    pub fn is_clean(&self) -> bool {
        self.failed.is_empty()
    }
}

#[derive(Default)]
struct RegistryState {
    closed: bool,
    processes: BTreeMap<EntityId, Weak<ProcessShared>>,
}

/// Shared registry of live managed processes. Cloning shares the same registry.
#[derive(Clone, Default)]
pub struct ProcessRegistry {
    inner: Arc<Mutex<RegistryState>>,
}

impl ProcessRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, RegistryState> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn register(&self, process: &Arc<ProcessShared>) -> Result<(), SandboxError> {
        let mut state = self.state();
        if state.closed {
            return Err(SandboxError::RegistryClosed);
        }
        state
            .processes
            .insert(process.id.clone(), Arc::downgrade(process));
        Ok(())
    }

    pub(crate) fn remove(&self, id: &EntityId) {
        self.state().processes.remove(id);
    }

    fn live(&self) -> Vec<Arc<ProcessShared>> {
        let mut state = self.state();
        state
            .processes
            .retain(|_, process| process.upgrade().is_some_and(|p| !p.is_finished()));
        state.processes.values().filter_map(Weak::upgrade).collect()
    }

    /// Identifiers of every live managed process.
    pub fn live_ids(&self) -> Vec<EntityId> {
        self.live()
            .iter()
            .map(|process| process.id.clone())
            .collect()
    }

    pub fn len(&self) -> usize {
        self.live().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether new processes may start.
    pub fn is_accepting(&self) -> bool {
        !self.state().closed
    }

    /// Refuse new processes (emergency stop, shutdown, drive removal).
    pub fn close(&self) {
        self.state().closed = true;
    }

    /// Accept new processes again after a stop was cleared.
    pub fn reopen(&self) {
        self.state().closed = false;
    }

    /// Kill every live tree and confirm each exit within [`DEFAULT_TERMINATION_GRACE`].
    pub fn terminate_all(&self, reason: StopReason) -> TerminationReport {
        self.terminate_all_within(reason, DEFAULT_TERMINATION_GRACE)
    }

    /// Kill every live tree at the same time and confirm each exit within `grace`, which
    /// starts with the first kill.
    pub fn terminate_all_within(&self, reason: StopReason, grace: Duration) -> TerminationReport {
        self.stop_all(reason, grace, thread::Builder::new)
    }

    /// Stop every live tree, each on a `thread` of its own.
    fn stop_all(
        &self,
        reason: StopReason,
        grace: Duration,
        thread: impl Fn() -> thread::Builder,
    ) -> TerminationReport {
        let mut report = TerminationReport {
            reason,
            terminated: Vec::new(),
            already_exited: Vec::new(),
            failed: Vec::new(),
        };
        let deadline = Instant::now() + grace;
        let live = self.live();
        let ends = side_by_side(&live, thread, |process| stop(process, reason, deadline));
        for (process, ended) in live.iter().zip(ends) {
            report.add(&process.id, ended, grace);
        }
        report
    }

    /// Close the registry and terminate everything (daemon shutdown, emergency stop,
    /// drive removal).
    pub fn shutdown(&self, reason: StopReason) -> TerminationReport {
        self.close();
        self.terminate_all(reason)
    }
}

/// Stop one tree. Tells how it ended, or nothing if it has not by `deadline`.
fn stop(
    process: &ProcessShared,
    reason: StopReason,
    deadline: Instant,
) -> Option<Result<ExitStatusInfo, SandboxError>> {
    let ended = process.wait_finished(Some(Duration::ZERO));
    // Another stop may have ended it, and have left something running: that goes on
    // below, like a tree that still runs. One that ended by itself was not stopped.
    if matches!(&ended, Some(Ok(status)) if status.killed_by.is_none()) {
        return ended;
    }
    if let Err(error) = process.kill(KillReason::Stopped(reason), deadline) {
        return Some(Err(error));
    }
    process.wait_finished(Some(deadline.saturating_duration_since(Instant::now())))
}

/// Do `work` for every item at the same time, each on a `thread` of its own. The results
/// have the order of the items.
pub(crate) fn side_by_side<T: Sync, R: Send>(
    items: &[T],
    thread: impl Fn() -> thread::Builder,
    work: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let work = &work;
    thread::scope(|scope| {
        let started: Vec<_> = items
            .iter()
            .map(|item| thread().spawn_scoped(scope, move || work(item)))
            .collect();
        // A program that is to be stopped may have used up the threads of this user.
        let results: Vec<_> = started
            .into_iter()
            .zip(items)
            .map(|(thread, item)| thread.map_err(|_| work(item)))
            .collect();
        results
            .into_iter()
            .map(|result| match result {
                Ok(thread) => thread
                    .join()
                    .unwrap_or_else(|cause| panic::resume_unwind(cause)),
                Err(result) => result,
            })
            .collect()
    })
}

impl std::fmt::Debug for ProcessRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.state();
        f.debug_struct("ProcessRegistry")
            .field("closed", &state.closed)
            .field("tracked", &state.processes.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::process::Command;
    use std::sync::mpsc;

    use super::*;
    #[cfg(unix)]
    use crate::{
        EnforcementPlan, Mount, NetworkMode, Sandbox, SandboxLevel, SandboxRequest, backend,
    };

    #[test]
    fn all_work_starts_before_any_of_it_ends() {
        let (started, starts) = mpsc::channel();
        let starts = Mutex::new(starts);
        let results = side_by_side(&[1, 2, 3, 4], thread::Builder::new, |item| {
            started.send(()).unwrap();
            if *item == 1 {
                // As a tree that cannot be stopped: it ends after all have started.
                let starts = starts.lock().unwrap();
                for _ in 0..4 {
                    starts
                        .recv_timeout(Duration::from_secs(60))
                        .expect("the others wait for the first");
                }
            }
            item * 10
        });
        assert_eq!(results, [10, 20, 30, 40]);
        assert!(side_by_side(&[], thread::Builder::new, |item: &i32| *item).is_empty());
    }

    /// A thread that no system starts, because of the size of its stack.
    #[cfg(target_os = "linux")]
    fn refused() -> thread::Builder {
        thread::Builder::new().stack_size(usize::MAX / 4)
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn work_without_a_thread_is_done_all_the_same() {
        assert!(refused().spawn(|| ()).is_err());
        let caller = thread::current().id();
        let results = side_by_side(&[1, 2], refused, |item| (*item, thread::current().id()));
        assert_eq!(results, [(1, caller), (2, caller)]);
    }

    /// The grace starts with the first kill, also when the trees are stopped in turn.
    #[cfg(target_os = "linux")]
    #[test]
    fn all_trees_share_one_grace() {
        let registry = ProcessRegistry::new();
        let plan = plan();
        // Nothing ever tells that these have ended.
        let trees = [(); 10].map(|()| {
            let id = EntityId::generate("proc").unwrap();
            let process = ProcessShared::new(id, Arc::clone(&plan), registry.clone());
            Arc::new(process)
        });
        for tree in &trees {
            registry.register(tree).unwrap();
        }
        let grace = Duration::from_secs(2);
        let started = Instant::now();
        let report = registry.stop_all(StopReason::EmergencyStop, grace, refused);
        assert_eq!(report.failed.len(), trees.len());
        assert!(started.elapsed() >= grace);
        assert!(started.elapsed() < grace * 5, "{:?}", started.elapsed());
    }

    #[cfg(unix)]
    fn plan() -> Arc<EnforcementPlan> {
        let folder = tempfile::tempdir().unwrap();
        let sandbox = Sandbox::new("/bin/sh");
        let request = SandboxRequest::new(SandboxLevel::Direct, folder.path(), folder.path())
            .with_mount(Mount::read_write(folder.path()))
            .with_network(NetworkMode::Normal)
            .allow_direct();
        Arc::new(sandbox.negotiate(&request).unwrap())
    }

    /// Such a tree is no longer running, but the other stop may have left a part of it.
    #[cfg(unix)]
    #[test]
    fn a_tree_that_another_stop_ended_is_checked_too() {
        let plan = plan();
        for (killed_by, goes_on) in [(Some(KillReason::Requested), false), (None, true)] {
            let id = EntityId::generate("proc").unwrap();
            let mut command = Command::new("/bin/sleep");
            command.arg("600");
            backend::configure(&mut command, &id);
            let mut left = command.spawn().unwrap();
            let tree = backend::contain(&left, &id).unwrap();
            assert_eq!(tree.tree().unwrap(), [left.id()]);

            let process = ProcessShared::new(id, Arc::clone(&plan), ProcessRegistry::new());
            assert!(process.tree.set(tree).is_ok());
            let ended = ExitStatusInfo {
                code: Some(0),
                signal: None,
                killed_by,
                elapsed: Duration::ZERO,
                output_complete: true,
            };
            process.finish(Ok(ended.clone()));
            let deadline = Instant::now() + Duration::from_secs(60);
            let result = stop(&process, StopReason::EmergencyStop, deadline);
            let runs = left.try_wait().unwrap().is_none();
            let _ = left.kill();
            left.wait().unwrap();
            assert_eq!(result, Some(Ok(ended)));
            assert_eq!(runs, goes_on);
        }
    }

    #[test]
    fn a_program_another_stop_ended_first_counts_as_stopped() {
        let ended = |killed_by| {
            Some(Ok(ExitStatusInfo {
                code: None,
                signal: Some(9),
                killed_by,
                elapsed: Duration::ZERO,
                output_complete: true,
            }))
        };
        let mut report = TerminationReport {
            reason: StopReason::EmergencyStop,
            terminated: vec![],
            already_exited: vec![],
            failed: vec![],
        };
        let ids = ["stopped", "cancelled", "alone", "stuck"].map(|id| EntityId::new(id).unwrap());
        let stopped = KillReason::Stopped(StopReason::EmergencyStop);
        report.add(&ids[0], ended(Some(stopped)), Duration::ZERO);
        report.add(&ids[1], ended(Some(KillReason::Requested)), Duration::ZERO);
        report.add(&ids[2], ended(None), Duration::ZERO);
        report.add(&ids[3], None, Duration::ZERO);
        assert_eq!(report.terminated, ids[..2]);
        assert_eq!(report.already_exited, ids[2..3]);
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].id, ids[3]);
    }
}
