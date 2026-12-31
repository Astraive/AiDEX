//! Every open terminal.

use std::{
    fmt,
    path::PathBuf,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

use aidex_core::EntityId;

use crate::{Attachment, End, Size, TerminalError, TerminalInfo, lock::locked, session::Session};

/// Terminals that are kept at the same time. One that has ended makes room for a new one.
pub const MAX_TERMINALS: usize = 16;

/// What a terminal is opened with.
#[derive(Clone, Debug)]
pub struct OpenRequest {
    pub workspace_id: EntityId,
    /// The folder of the workspace. The shell starts there.
    pub folder: PathBuf,
    pub size: Size,
}

#[derive(Default)]
struct State {
    sessions: Vec<Arc<Session>>,
    stopping: bool,
}

impl Drop for State {
    fn drop(&mut self) {
        for session in &self.sessions {
            let _ = session.end(End::Kill);
        }
    }
}

/// The terminals of one daemon, in the order they were opened. A clone is the same ones.
/// They end when the last clone is dropped.
#[derive(Clone, Default)]
pub struct Terminals {
    state: Arc<Mutex<State>>,
}

impl fmt::Debug for Terminals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Terminals").finish_non_exhaustive()
    }
}

impl Terminals {
    /// Start the user's shell. `check` can refuse it: no terminal is ended between the
    /// check and the start, so one that `check` let through is there for [`Self::end_all`].
    pub fn open<E: From<TerminalError>>(
        &self,
        request: OpenRequest,
        check: impl FnOnce() -> Result<(), E>,
    ) -> Result<TerminalInfo, E> {
        let mut state = locked(&self.state);
        if state.stopping {
            return Err(TerminalError::Stopping.into());
        }
        check()?;
        if state.sessions.len() >= MAX_TERMINALS {
            let ended = state.sessions.iter().position(|one| one.has_ended());
            let ended = ended.ok_or(TerminalError::TooMany {
                limit: MAX_TERMINALS,
            })?;
            state.sessions.remove(ended);
        }
        let session = Session::open(request.workspace_id, &request.folder, request.size)?;
        let info = session.info();
        state.sessions.push(session);
        Ok(info)
    }

    fn session(&self, id: &EntityId) -> Result<Arc<Session>, TerminalError> {
        let state = locked(&self.state);
        let found = state.sessions.iter().find(|one| one.id() == id);
        found.cloned().ok_or(TerminalError::NotFound)
    }

    pub fn list(&self) -> Vec<TerminalInfo> {
        let sessions = locked(&self.state).sessions.clone();
        sessions.iter().map(|session| session.info()).collect()
    }

    /// Type `input` into a terminal. It is queued and written in order.
    pub fn write(&self, id: &EntityId, input: &str) -> Result<(), TerminalError> {
        self.session(id)?.write(input)
    }

    pub fn resize(&self, id: &EntityId, size: Size) -> Result<TerminalInfo, TerminalError> {
        let session = self.session(id)?;
        session.resize(size)?;
        Ok(session.info())
    }

    /// Read the output after the place `after`: 0 for all that is kept.
    pub fn attach(
        &self,
        id: &EntityId,
        after: u64,
    ) -> Result<(TerminalInfo, Attachment), TerminalError> {
        let session = self.session(id)?;
        let attachment = session.output().attach(after)?;
        Ok((session.info(), attachment))
    }

    /// End a terminal with everything that was started in it, and forget it. It stays when
    /// something in it could not be ended.
    pub fn close(&self, id: &EntityId) -> Result<(), TerminalError> {
        let session = self.session(id)?;
        session.end(End::Hangup)?;
        locked(&self.state).sessions.retain(|one| one.id() != id);
        Ok(())
    }

    /// Begin to end all terminals at once. They stay in the list as ended ones.
    pub fn end_all(&self, how: End) -> Ending {
        let sessions = locked(&self.state).sessions.clone();
        Ending(
            sessions
                .into_iter()
                .map(|session| thread::spawn(move || (session.is_running(), session.end(how))))
                .collect(),
        )
    }

    /// End all terminals and open no more.
    pub fn shut_down(&self, how: End) -> Ending {
        locked(&self.state).stopping = true;
        self.end_all(how)
    }
}

/// Terminals that are being ended.
#[must_use = "wait for the terminals to end"]
pub struct Ending(Vec<JoinHandle<(bool, Result<(), TerminalError>)>>);

/// What came of ending all terminals.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct EndReport {
    /// Terminals that were running and are not any more.
    pub ended: usize,
    /// Terminals in which something is still running.
    pub failed: usize,
}

impl Ending {
    pub fn wait(self) -> EndReport {
        let mut report = EndReport::default();
        for ending in self.0 {
            match ending.join() {
                Ok((was_running, Ok(()))) => report.ended += usize::from(was_running),
                Ok((_, Err(_))) | Err(_) => report.failed += 1,
            }
        }
        report
    }
}
