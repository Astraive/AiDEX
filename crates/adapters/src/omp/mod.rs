//! Oh My Pi (OMP), driven through its RPC mode.
mod chunks;
mod launch;
mod protocol;
pub(crate) use launch::launch;
pub(crate) use protocol::{Rpc, dismissal, outside_workspace};
