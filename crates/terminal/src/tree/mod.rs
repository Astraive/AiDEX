//! The shell of a terminal and everything that was started in it.

use std::time::Duration;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub(crate) use unix::Tree;
#[cfg(windows)]
pub(crate) use windows::Tree;

/// How long programs have to end on their own when their terminal is closed.
const GRACE: Duration = Duration::from_secs(1);
/// How often it is looked whether they have.
const INTERVAL: Duration = Duration::from_millis(20);
