//! Registry of every live managed process, for cancel, daemon shutdown, emergency stop,
//! and drive removal.

use std::{
    collections::{BTreeMap, BTreeSet},
    panic,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    thread,
    time::{Duration, Instant},
};

use aidex_core::EntityId;
use serde::Serialize;

use crate::{
    SandboxError,
    backend::{Reach, TreeHandle, Wait},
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
    fn add(&mut self, id: EntityId, end: End) {
        match end {
            End::Terminated => self.terminated.push(id),
            End::AlreadyExited => self.already_exited.push(id),
            End::Failed(message) => self.failed.push(TerminationFailure { id, message }),
        }
    }

    /// True when nothing is left running.
    pub fn is_clean(&self) -> bool {
        self.failed.is_empty()
    }
}

/// How the stop of a tree ended: the list of the report it belongs in.
#[derive(Debug, Eq, PartialEq)]
enum End {
    Terminated,
    AlreadyExited,
    Failed(String),
}

impl End {
    /// How a process ended that ran when it was told to stop.
    fn of(ended: Option<Result<ExitStatusInfo, SandboxError>>, grace: Duration) -> Self {
        match ended {
            // The first reason is kept: a cancelled call may have been a moment earlier.
            Some(Ok(status)) if status.killed_by.is_some() => Self::Terminated,
            Some(Ok(_)) => Self::AlreadyExited,
            Some(Err(error)) => Self::Failed(error.to_string()),
            None => Self::Failed(format!("did not exit within {} ms", grace.as_millis())),
        }
    }
}

#[derive(Default)]
struct RegistryState {
    closed: bool,
    processes: BTreeMap<EntityId, Weak<ProcessShared>>,
    /// The trees that are being stopped, and the ones a stop left something running of.
    unstopped: BTreeMap<EntityId, Arc<TreeHandle>>,
}

impl RegistryState {
    fn live(&mut self) -> Vec<Arc<ProcessShared>> {
        self.processes
            .retain(|_, process| process.upgrade().is_some_and(|p| !p.is_finished()));
        self.processes.values().filter_map(Weak::upgrade).collect()
    }

    /// The unstopped trees that are not among the live ones: their target has ended.
    fn left(&mut self) -> Vec<(EntityId, Arc<TreeHandle>)> {
        let live: BTreeSet<_> = self.live().iter().map(|p| p.id.clone()).collect();
        let unstopped = self.unstopped.iter();
        unstopped
            .filter(|(id, _)| !live.contains(id))
            .map(|(id, tree)| (id.clone(), Arc::clone(tree)))
            .collect()
    }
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

    /// Run `stop`, which stops `tree`. The registry knows the tree from then on until
    /// nothing of it runs, also when its target and its handle are gone earlier.
    pub(crate) fn stopping(
        &self,
        id: &EntityId,
        tree: &Arc<TreeHandle>,
        stop: impl FnOnce() -> Result<(), SandboxError>,
    ) -> Result<(), SandboxError> {
        self.state().unstopped.insert(id.clone(), Arc::clone(tree));
        let result = stop();
        if result.is_ok() {
            self.forget(id);
        } else {
            // What earlier stops left may have ended by itself.
            let left = self.state().left();
            for (id, _) in left.iter().filter(|(_, tree)| tree.is_over()) {
                self.forget(id);
            }
        }
        result
    }

    fn forget(&self, id: &EntityId) {
        self.state().unstopped.remove(id);
    }

    fn live(&self) -> Vec<Arc<ProcessShared>> {
        self.state().live()
    }

    /// Identifiers of every live managed process. A tree whose target has ended is not
    /// among them, also when a stop left a program of it running.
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

    /// Kill every live tree, and what earlier stops left of others, at the same time and
    /// confirm each exit within `grace`, which starts with the first kill.
    pub fn terminate_all_within(&self, reason: StopReason, grace: Duration) -> TerminationReport {
        self.stop_all(reason, grace, thread::Builder::new)
    }

    /// Stop every tree, each on a `thread` of its own.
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
        // A program of another user may end by itself, so that is waited for, too.
        let wait = Wait::all(Instant::now() + grace);
        let trees: Vec<_> = {
            let mut state = self.state();
            let live = state.live().into_iter().map(Tree::Live);
            live.chain(state.left().into_iter().map(Tree::Left))
                .collect()
        };
        let ends = side_by_side(&trees, thread, |tree| match tree {
            Tree::Live(process) => Some(End::of(stop(process, reason, wait), grace)),
            Tree::Left((id, tree)) => self.stop_left(id, tree, wait),
        });
        for (tree, end) in trees.into_iter().zip(ends) {
            if let Some(end) = end {
                report.add(tree.into_id(), end);
            }
        }
        report
    }

    /// Stop what is left of a tree whose target has ended. Nothing if it is over by now.
    fn stop_left(&self, id: &EntityId, tree: &Arc<TreeHandle>, wait: Wait) -> Option<End> {
        if tree.is_over() {
            self.forget(id);
            return None;
        }
        let stopped = self.stopping(id, tree, || tree.kill(Reach::Strays, wait));
        Some(match stopped {
            Ok(()) => End::Terminated,
            Err(error) => End::Failed(error.to_string()),
        })
    }

    /// Close the registry and terminate everything (daemon shutdown, emergency stop,
    /// drive removal).
    pub fn shutdown(&self, reason: StopReason) -> TerminationReport {
        self.close();
        self.terminate_all(reason)
    }
}

/// A tree that the registry stops.
enum Tree {
    Live(Arc<ProcessShared>),
    /// Its target has ended.
    Left((EntityId, Arc<TreeHandle>)),
}

impl Tree {
    fn into_id(self) -> EntityId {
        match self {
            Self::Live(process) => process.id.clone(),
            Self::Left((id, _)) => id,
        }
    }
}

/// Stop one tree. Tells how it ended, or nothing if it has not after `wait`.
fn stop(
    process: &ProcessShared,
    reason: StopReason,
    wait: Wait,
) -> Option<Result<ExitStatusInfo, SandboxError>> {
    let ended = process.wait_finished(Some(Duration::ZERO));
    // Another stop may have ended it, and have left something running: that goes on
    // below, like a tree that still runs. One that ended by itself was not stopped.
    if matches!(&ended, Some(Ok(status)) if status.killed_by.is_none()) {
        return ended;
    }
    if let Err(error) = process.kill(KillReason::Stopped(reason), wait) {
        return Some(Err(error));
    }
    process.wait_finished(Some(wait.until.saturating_duration_since(Instant::now())))
}

/// Do `work` for every item at the same time, each on a `thread` of its own. The results
/// have the order of the items.
fn side_by_side<T: Sync, R: Send>(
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
    use std::process::{Child, Command};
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

    /// A program that runs, and the tree that it is all of.
    #[cfg(unix)]
    fn tree() -> (EntityId, Child, Arc<TreeHandle>) {
        let id = EntityId::generate("proc").unwrap();
        let mut command = Command::new("/bin/sleep");
        command.arg("600");
        backend::configure(&mut command, &id);
        let program = command.spawn().unwrap();
        let tree = backend::contain(&program, &id).unwrap();
        assert_eq!(tree.tree().unwrap(), [program.id()]);
        (id, program, Arc::new(tree))
    }

    #[cfg(unix)]
    #[test]
    fn a_tree_that_a_stop_left_is_known_until_nothing_of_it_runs() {
        let registry = ProcessRegistry::new();
        let known = || {
            let state = registry.state();
            state.unstopped.keys().cloned().collect::<BTreeSet<_>>()
        };
        let fail = |id, tree| {
            let failure = Err(SandboxError::NotStopped(String::new()));
            assert!(registry.stopping(id, tree, || failure).is_err());
        };
        let (first, second) = (tree(), tree());
        let ids = [&first.0, &second.0].map(Clone::clone);
        fail(&first.0, &first.2);
        fail(&second.0, &second.2);
        let after_both = known();
        // The first one ends by itself.
        let (_, mut program, _) = first;
        program.kill().unwrap();
        program.wait().unwrap();
        fail(&second.0, &second.2);
        let after_the_first_ended = known();
        let (id, mut program, tree) = second;
        let grace = Duration::from_secs(60);
        let report = registry.terminate_all_within(StopReason::EmergencyStop, grace);
        let _ = program.kill();
        program.wait().unwrap();
        assert_eq!(report.terminated, [id], "{report:?}");
        assert!(report.is_clean(), "{report:?}");
        assert!(tree.is_over());
        assert_eq!(after_both, BTreeSet::from(ids.clone()));
        assert_eq!(after_the_first_ended, BTreeSet::from([ids[1].clone()]));
        assert!(known().is_empty());
    }

    /// A cancelled call may be stopping it when the registry stop begins.
    #[cfg(unix)]
    #[test]
    fn a_tree_that_runs_while_another_stop_waits_is_counted_once() {
        let registry = ProcessRegistry::new();
        let (id, mut program, tree) = tree();
        let process = ProcessShared::new(id.clone(), plan(), registry.clone());
        assert!(process.tree.set(Arc::clone(&tree)).is_ok());
        let process = Arc::new(process);
        registry.register(&process).unwrap();
        let report = registry.stopping(&id, &tree, || {
            // Nothing ever tells that the target has ended.
            let report = registry.terminate_all_within(StopReason::EmergencyStop, Duration::ZERO);
            assert_eq!(report.failed.len(), 1, "{report:?}");
            assert!(report.terminated.is_empty(), "{report:?}");
            assert!(report.already_exited.is_empty(), "{report:?}");
            Ok(())
        });
        let _ = program.kill();
        program.wait().unwrap();
        assert_eq!(report, Ok(()));
    }

    /// Such a tree is no longer running, but the other stop may have left a part of it.
    #[cfg(unix)]
    #[test]
    fn a_tree_that_another_stop_ended_is_checked_too() {
        let plan = plan();
        for (killed_by, goes_on) in [(Some(KillReason::Requested), false), (None, true)] {
            let (id, mut left, tree) = tree();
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
            let wait = Wait::all(Instant::now() + Duration::from_secs(60));
            let result = stop(&process, StopReason::EmergencyStop, wait);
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
            let ended = Some(Ok(ExitStatusInfo {
                code: None,
                signal: Some(9),
                killed_by,
                elapsed: Duration::ZERO,
                output_complete: true,
            }));
            End::of(ended, Duration::ZERO)
        };
        let stopped = KillReason::Stopped(StopReason::EmergencyStop);
        assert_eq!(ended(Some(stopped)), End::Terminated);
        assert_eq!(ended(Some(KillReason::Requested)), End::Terminated);
        assert_eq!(ended(None), End::AlreadyExited);
        assert!(matches!(End::of(None, Duration::ZERO), End::Failed(_)));
    }
}
