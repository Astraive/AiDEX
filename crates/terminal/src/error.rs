use std::fmt;

use aidex_core::ServiceErrorCode;

/// Why a terminal call was refused or failed. Messages never hold output or input.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TerminalError {
    /// No terminal has this id, or it was closed.
    NotFound,
    /// As many terminals as AiDEX keeps are still running.
    TooMany { limit: usize },
    /// The size is outside what a terminal can have.
    InvalidSize,
    /// Output cannot be read from this point: the terminal has not written that much, or
    /// the point is inside a character.
    InvalidSequence { latest: u64 },
    /// The shell has ended, so nothing can be written to it.
    Exited,
    /// The programs in the terminal do not read what was already written to it.
    InputFull { limit: usize },
    /// AiDEX is stopping and opens no more terminals.
    Stopping,
    /// The shell could not be started.
    Start(String),
    /// Something that was started in the terminal could not be ended.
    StillRunning(String),
}

impl TerminalError {
    pub fn code(&self) -> ServiceErrorCode {
        match self {
            Self::NotFound => ServiceErrorCode::NotFound,
            Self::InvalidSize | Self::InvalidSequence { .. } => ServiceErrorCode::InvalidArgument,
            Self::TooMany { .. } | Self::Exited | Self::StillRunning(_) => {
                ServiceErrorCode::Conflict
            }
            Self::InputFull { .. } | Self::Stopping | Self::Start(_) => {
                ServiceErrorCode::Unavailable
            }
        }
    }

    /// A stable name for clients.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::NotFound => "terminal_not_found",
            Self::TooMany { .. } => "too_many_terminals",
            Self::InvalidSize => "invalid_size",
            Self::InvalidSequence { .. } => "invalid_sequence",
            Self::Exited => "terminal_exited",
            Self::InputFull { .. } => "input_full",
            Self::Stopping => "stopping",
            Self::Start(_) => "cannot_start",
            Self::StillRunning(_) => "still_running",
        }
    }
}

impl fmt::Display for TerminalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("this terminal does not exist or was closed"),
            Self::TooMany { limit } => {
                write!(f, "{limit} terminals are open; close one to open another")
            }
            Self::InvalidSize => f.write_str("a terminal has 2 to 1000 columns and 1 to 1000 rows"),
            Self::InvalidSequence { latest } => write!(
                f,
                "`after` must be a `seq` of this terminal (the latest is {latest})"
            ),
            Self::Exited => f.write_str("the shell of this terminal has ended"),
            Self::InputFull { limit } => write!(
                f,
                "the program in this terminal is not reading its input ({} KiB are waiting)",
                limit / 1024
            ),
            Self::Stopping => f.write_str("AiDEX is stopping"),
            Self::Start(reason) => write!(f, "the terminal could not be opened: {reason}"),
            Self::StillRunning(reason) => write!(f, "the terminal has not ended: {reason}"),
        }
    }
}

impl std::error::Error for TerminalError {}
