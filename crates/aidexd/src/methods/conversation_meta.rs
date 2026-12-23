//! Conversation metadata methods (`conversation.*`): what a list shows and
//! filters by without changing the conversation's configuration.
//! No method of this domain is registered yet.

use crate::{
    router::{Router, RouterError},
    services::Services,
};
use std::sync::Arc;

pub(crate) fn register(_router: &mut Router, _services: &Arc<Services>) -> Result<(), RouterError> {
    Ok(())
}
