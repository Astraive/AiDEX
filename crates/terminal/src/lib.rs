//! Interactive terminals of the local user.
//!
//! A terminal is the user's own shell on a pseudo-terminal. It is not a tool: no policy
//! judges it, no sandbox confines it, and nothing in AiDEX but a user's action opens one
//! or writes to one. [`Terminals`] keeps the open ones, [`Attachment`] reads the output of
//! one from any point of its scrollback, and a terminal that ends takes everything that
//! was started in it along. Output stays in memory: this crate writes no file and no log.

mod environment;
mod error;
mod line;
mod output;
mod scrollback;
mod session;
mod shell;
mod terminals;
mod tree;

pub use error::TerminalError;
pub use output::{Attachment, Exit, TerminalEvent};
pub use scrollback::{MAX_BYTES, MAX_LINES};
pub use session::{End, Size, Status, TerminalInfo};
pub use terminals::{EndReport, Ending, MAX_TERMINALS, OpenRequest, Terminals};

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Lock `mutex`, also after a thread panicked while it held it.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
