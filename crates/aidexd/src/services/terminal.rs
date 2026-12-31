//! Interactive terminals of the local user.

use aidex_terminal::Terminals;

/// The open terminals. They are kept in memory only and end with the daemon.
#[derive(Debug, Default)]
pub struct TerminalService {
    terminals: Terminals,
}

impl TerminalService {
    pub(crate) fn terminals(&self) -> &Terminals {
        &self.terminals
    }
}
