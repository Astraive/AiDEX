//! `cleanup.*` methods: what the drive left on the host.
//! No method of this domain is registered yet.

use crate::{
    router::{Router, RouterError},
    services::Services,
};
use std::sync::Arc;

pub(crate) fn register(_router: &mut Router, _services: &Arc<Services>) -> Result<(), RouterError> {
    Ok(())
}
