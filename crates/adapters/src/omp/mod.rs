//! Oh My Pi (OMP), driven through its RPC mode.
mod chunks;
mod credentials;
mod cwd;
mod home;
mod launch;
mod protocol;
mod resolve;
pub(crate) use home::{Home, Opening, Session};
pub(crate) use launch::launch;
pub(crate) use protocol::{Rpc, dismissal, outside_workspace};
pub use resolve::ExecutableSource;
pub(crate) use resolve::resolve;
