//! Oh My Pi (OMP), driven through its RPC mode.
mod chunks;
mod credentials;
mod cwd;
mod home;
mod launch;
mod protocol;
mod python;
mod resolve;
mod settings;
mod trust;
pub(crate) use home::{Home, Opening, Session};
pub(crate) use launch::launch;
pub(crate) use protocol::{Rpc, dismissal, outside_workspace};
pub use resolve::ExecutableSource;
pub(crate) use resolve::resolve;
pub use trust::{TrustItem, TrustKind, TrustState, WorkspaceTrust};
pub(crate) use trust::{get as trust, set as decide_trust, trusted};
