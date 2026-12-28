//! Following an install, and stopping it before its version becomes the active one.

use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

use serde::{Deserialize, Serialize};

use crate::{Hook, UpdateError};

const OPEN: u8 = 0;
const CANCELLED: u8 = 1;
const CLOSED: u8 = 2;

/// Stops an install. Copies share one state. It is honoured between and inside copies,
/// hashes, and self-test commands, until the new version starts to be activated.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicU8>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// Ask the install to stop. `true` means that it will not activate its version;
    /// `false` means that it is too late.
    pub fn cancel(&self) -> bool {
        self.settle(CANCELLED) == CANCELLED
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire) == CANCELLED
    }

    /// Refuse every later [`cancel`](Self::cancel), unless one came first.
    pub(crate) fn close(&self) -> Result<(), UpdateError> {
        if self.settle(CLOSED) == CANCELLED {
            return Err(UpdateError::Cancelled);
        }
        Ok(())
    }

    /// Leave the open state for `next` and return the state that won.
    fn settle(&self, next: u8) -> u8 {
        self.0
            .compare_exchange(OPEN, next, Ordering::AcqRel, Ordering::Acquire)
            .map_or_else(|settled| settled, |_| next)
    }
}

/// What an install is doing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Looking at the package and the free space, hashing an archive that has a
    /// `SHA256SUMS`, and hashing the installed copy if it has the same version.
    #[default]
    Check,
    /// Copying or extracting the package to the drive.
    Copy,
    /// Reading the copy back and hashing every file.
    Verify,
    /// Running the new programs.
    Test,
    /// Making the new version the active one. It cannot be cancelled any more.
    Activate,
}

/// How far an install is. `bytes_done` never goes back. `bytes_total` grows if an
/// installed copy of the same version turns out to be damaged.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub phase: Phase,
    /// Bytes read or written, over all phases.
    pub bytes_done: u64,
    pub bytes_total: u64,
    /// The installed version is damaged, and the package has not taken its place yet.
    pub damaged: bool,
}

/// Who follows [`Updater::apply_monitored`](crate::Updater::apply_monitored).
pub struct Monitor<'a> {
    pub cancel: &'a CancelToken,
    /// Called at every phase and after every block of bytes, so it must be quick.
    pub progress: &'a mut dyn FnMut(Progress),
    pub checkpoint: Hook<'a>,
}

/// Counts the work of an install against what was announced.
pub(crate) struct Watch<'a> {
    pub cancel: &'a CancelToken,
    report: &'a mut dyn FnMut(Progress),
    now: Progress,
    /// Where `bytes_done` is when the current phase is complete.
    phase_end: u64,
}

impl<'a> Watch<'a> {
    pub fn new(cancel: &'a CancelToken, report: &'a mut dyn FnMut(Progress)) -> Self {
        Self {
            cancel,
            report,
            now: Progress::default(),
            phase_end: 0,
        }
    }

    /// Announce the bytes of all phases that are known to come.
    pub fn expect(&mut self, bytes: u64) {
        self.now.bytes_total = bytes;
    }

    /// Complete the current phase and start one that handles `bytes`.
    pub fn begin(&mut self, phase: Phase, bytes: u64) -> Result<(), UpdateError> {
        self.require()?;
        self.now.phase = phase;
        self.now.bytes_done = self.phase_end;
        self.phase_end = self.phase_end.saturating_add(bytes);
        self.now.bytes_total = self.now.bytes_total.max(self.phase_end);
        (self.report)(self.now);
        Ok(())
    }

    /// Count `bytes` of the current phase. `false` once the install was cancelled.
    pub fn advance(&mut self, bytes: u64) -> bool {
        if bytes > 0 {
            // The size of a compressed package is an estimate; stay within the phase.
            let done = self.now.bytes_done.saturating_add(bytes);
            self.now.bytes_done = done.min(self.phase_end);
            (self.report)(self.now);
        }
        !self.cancel.is_cancelled()
    }

    /// Tell whether the installed version is known to be damaged.
    pub fn damaged(&mut self, damaged: bool) {
        if self.now.damaged != damaged {
            self.now.damaged = damaged;
            (self.report)(self.now);
        }
    }

    /// Fail if the install was cancelled.
    pub fn require(&self) -> Result<(), UpdateError> {
        if self.cancel.is_cancelled() {
            return Err(UpdateError::Cancelled);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancel_and_the_activation_exclude_each_other() {
        let token = CancelToken::new();
        assert!(!token.is_cancelled());
        assert!(token.clone().cancel());
        assert!(token.is_cancelled());
        assert!(token.cancel(), "asking twice changes nothing");
        assert!(matches!(token.close(), Err(UpdateError::Cancelled)));

        let token = CancelToken::new();
        token.close().unwrap();
        assert!(!token.cancel());
        assert!(!token.is_cancelled());
        token.close().unwrap();
    }

    #[test]
    fn progress_stays_within_its_phase_and_ends_at_the_total() {
        let token = CancelToken::new();
        let mut seen = Vec::new();
        let mut report = |progress: Progress| seen.push((progress.phase, progress.bytes_done));
        let mut watch = Watch::new(&token, &mut report);
        watch.expect(30);
        watch.begin(Phase::Copy, 10).unwrap();
        assert!(watch.advance(0) && watch.advance(4) && watch.advance(40));
        watch.begin(Phase::Verify, 20).unwrap();
        assert!(watch.advance(3));
        watch.begin(Phase::Activate, 0).unwrap();
        assert_eq!(watch.now.bytes_total, 30);
        watch.begin(Phase::Verify, 5).unwrap();
        assert_eq!(watch.now.bytes_total, 35);
        token.cancel();
        assert!(!watch.advance(5));
        assert!(watch.begin(Phase::Activate, 0).is_err());
        assert_eq!(
            seen,
            [
                (Phase::Copy, 0),
                (Phase::Copy, 4),
                (Phase::Copy, 10),
                (Phase::Verify, 10),
                (Phase::Verify, 13),
                (Phase::Activate, 30),
                (Phase::Verify, 30),
                (Phase::Verify, 35),
            ]
        );
    }
}
