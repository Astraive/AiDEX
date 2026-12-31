//! One terminal: a shell, its pseudo-terminal, and what it wrote.

use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use aidex_core::{EntityId, Timestamp};
use portable_pty::{Child, PtyPair, native_pty_system};
use serde::{Deserialize, Serialize};

use crate::{
    TerminalError, environment,
    line::{Line, spawn},
    lock::locked,
    output::{Exit, Output},
    shell,
    tree::Tree,
};

const MAX_SIDE: u16 = 1000;
/// How long output is waited for that was written before the shell ended.
const LAST_OUTPUT: Duration = Duration::from_secs(2);
/// How long an ended terminal is waited for to say so.
const SETTLE: Duration = Duration::from_secs(4);

/// The size of a terminal in characters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Size {
    pub(crate) cols: u16,
    pub(crate) rows: u16,
}

impl Size {
    /// 2 to 1000 columns and 1 to 1000 rows.
    pub fn new(cols: u16, rows: u16) -> Result<Self, TerminalError> {
        if (2..=MAX_SIDE).contains(&cols) && (1..=MAX_SIDE).contains(&rows) {
            Ok(Self { cols, rows })
        } else {
            Err(TerminalError::InvalidSize)
        }
    }
}

/// How a terminal is ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum End {
    /// As when a window is closed: programs are told and have a moment to end.
    Hangup,
    /// At once.
    Kill,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Running,
    Exited,
}

/// What a client is told about a terminal.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalInfo {
    pub id: EntityId,
    pub workspace_id: EntityId,
    /// The name of the shell, such as `zsh`.
    pub shell: String,
    pub cols: u16,
    pub rows: u16,
    pub status: Status,
    /// How the shell ended, once it has.
    pub exit: Option<Exit>,
    pub opened_at: Timestamp,
    /// The place after the latest output.
    pub seq: u64,
}

pub(crate) struct Session {
    id: EntityId,
    workspace_id: EntityId,
    shell: String,
    opened_at: Timestamp,
    size: Mutex<Size>,
    output: Arc<Output>,
    line: Line,
    tree: Tree,
}

impl Session {
    pub(crate) fn open(
        workspace_id: EntityId,
        folder: &Path,
        size: Size,
    ) -> Result<Arc<Self>, TerminalError> {
        // Asked here, because a shell would start in the home folder instead.
        if !folder.is_dir() {
            let reason = "the folder of the workspace is not there";
            return Err(TerminalError::Start(reason.into()));
        }
        let id =
            EntityId::generate("term").map_err(|error| TerminalError::Start(error.to_string()))?;
        let environment = environment::build(std::env::vars_os(), id.as_str());
        let (command, shell) = shell::command(environment, folder);
        let PtyPair { slave, master } = native_pty_system()
            .openpty(size.into())
            .map_err(|error| TerminalError::Start(error.to_string()))?;
        let mut child = slave
            .spawn_command(command)
            .map_err(|error| TerminalError::Start(error.to_string()))?;
        drop(slave);
        let tree = Tree::contain(child.as_ref(), id.as_str()).map_err(|error| {
            let _ = child.kill();
            TerminalError::Start(error)
        })?;
        let output = Arc::new(Output::default());
        let line = Line::start(master, &output).map_err(|error| {
            let _ = tree.end(End::Kill);
            TerminalError::Start(error)
        })?;
        let session = Arc::new(Self {
            id,
            workspace_id,
            shell,
            opened_at: Timestamp::now(),
            size: Mutex::new(size),
            output,
            line,
            tree,
        });
        let waiting = Arc::clone(&session);
        spawn("aidex-terminal-wait", move || waiting.wait(child)).map_err(|error| {
            let _ = session.tree.end(End::Kill);
            TerminalError::Start(error)
        })?;
        Ok(session)
    }

    /// Wait for the shell. What it left running ends with it.
    fn wait(&self, mut child: Box<dyn Child + Send + Sync>) {
        let exit = match child.wait() {
            Ok(status) => Exit::from(&status),
            Err(_) => Exit {
                code: None,
                signal: None,
            },
        };
        self.tree.shell_ended();
        // What cannot be ended is told to the one who closes the terminal.
        let _ = self.end_programs(End::Hangup);
        self.output.wait_until_closed(LAST_OUTPUT);
        self.output.finish(exit);
    }

    fn end_programs(&self, how: End) -> Result<(), TerminalError> {
        self.line.close();
        self.tree.end(how).map_err(TerminalError::StillRunning)
    }

    /// End the shell and everything that was started in it.
    pub(crate) fn end(&self, how: End) -> Result<(), TerminalError> {
        self.end_programs(how)?;
        self.output.wait_until_finished(SETTLE);
        Ok(())
    }

    pub(crate) fn id(&self) -> &EntityId {
        &self.id
    }

    pub(crate) fn output(&self) -> &Arc<Output> {
        &self.output
    }

    pub(crate) fn is_running(&self) -> bool {
        self.output.exit().is_none()
    }

    /// Whether neither the shell nor anything it started is left.
    pub(crate) fn has_ended(&self) -> bool {
        !self.is_running() && self.tree.has_ended()
    }

    /// Nothing can be ended while the result is kept.
    #[cfg(all(test, unix))]
    pub(crate) fn busy(&self) -> std::sync::MutexGuard<'_, impl Sized> {
        self.tree.busy()
    }

    pub(crate) fn write(&self, input: &str) -> Result<(), TerminalError> {
        match self.is_running() {
            true => self.line.write(input.as_bytes()),
            false => Err(TerminalError::Exited),
        }
    }

    pub(crate) fn resize(&self, size: Size) -> Result<(), TerminalError> {
        let mut current = locked(&self.size);
        self.line.resize(size)?;
        *current = size;
        Ok(())
    }

    pub(crate) fn info(&self) -> TerminalInfo {
        let size = *locked(&self.size);
        let exit = self.output.exit();
        TerminalInfo {
            id: self.id.clone(),
            workspace_id: self.workspace_id.clone(),
            shell: self.shell.clone(),
            cols: size.cols,
            rows: size.rows,
            status: match exit {
                None => Status::Running,
                Some(_) => Status::Exited,
            },
            exit,
            opened_at: self.opened_at.clone(),
            seq: self.output.seq(),
        }
    }
}
