//! Registry of every live managed process, for cancel, daemon shutdown, emergency stop,
//! and drive removal.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::{Duration, Instant},
};

use aidex_core::EntityId;
use serde::Serialize;

use crate::{
    SandboxError,
    process::{ExitStatusInfo, KillReason, ProcessShared, StopReason},
};

/// Default time `terminate_all` waits for each tree to be confirmed dead.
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
    /// Killed by this call, or by another stop while it ran, and confirmed exited.
    pub terminated: Vec<EntityId>,
    /// Already finished (or finishing on its own) before this call.
    pub already_exited: Vec<EntityId>,
    /// Kill failed or exit was not confirmed within the grace period.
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

    /// Kill every live tree and confirm each exit within `grace`.
    pub fn terminate_all_within(&self, reason: StopReason, grace: Duration) -> TerminationReport {
        let mut report = TerminationReport {
            reason,
            terminated: Vec::new(),
            already_exited: Vec::new(),
            failed: Vec::new(),
        };
        let mut killed = Vec::new();
        for process in self.live() {
            // Another stop may have ended it while the ones before it were killed.
            let ended = process.wait_finished(Some(Duration::ZERO));
            if ended.is_some() {
                report.add(&process.id, ended, grace);
                continue;
            }
            match process.kill(KillReason::Stopped(reason), Instant::now() + grace) {
                Ok(()) => killed.push(process),
                Err(error) => report.failed.push(TerminationFailure {
                    id: process.id.clone(),
                    message: error.to_string(),
                }),
            }
        }
        let deadline = Instant::now() + grace;
        for process in killed {
            let remaining = deadline.saturating_duration_since(Instant::now());
            report.add(&process.id, process.wait_finished(Some(remaining)), grace);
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
    use super::*;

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
