//! JSON-RPC adapters, one module per domain.
//!
//! Each `methods/<domain>.rs` exposes
//! `pub(crate) fn register(router: &mut Router, services: &Arc<Services>) -> Result<(), RouterError>`,
//! registers `<domain>.<verb>` methods (and `<domain>.subscribe` streams that
//! emit `<domain>.event` notifications), and keeps domain logic in its crate.
//! Add one `pub mod` line and one `register` line below per domain.

pub mod approvals;
pub mod artifacts;
pub mod attachments;
pub mod auth;
pub mod automations;
pub mod cleanup;
pub mod context;
pub mod conversation_meta;
pub mod daemon;
pub mod emergency;
pub mod events;
pub mod inference;
pub mod mcp;
pub mod memory;
pub mod models;
pub mod native;
pub mod native_fork;
pub mod native_history;
pub mod native_view;
pub mod plugins;
pub mod policy;
pub mod remote;
pub mod runtime;
pub mod runtime_session;
pub mod scm;
pub mod sessions;
pub mod settings;
pub mod skills;
pub mod spaces;
pub mod terminal;
pub mod themes;
pub mod tools;
pub mod update;
pub mod usage;
pub mod vault;
pub mod web;
pub mod workspace;
pub mod workspace_live;
pub mod worktrees;

use crate::{
    errors::RpcError,
    router::{Router, RouterError},
    services::Services,
};
use aidex_core::{EntityId, ServiceErrorCode};
use aidex_events::{EventKind, EventScope};
use serde_json::json;
use std::sync::Arc;

/// Record the audit event of a change that has already committed.
///
/// The change is not undone if the append fails, so the failure is reported
/// explicitly instead of being swallowed: an `internal` error whose
/// `data` is `{"reason": "event_not_recorded", "committed": true}`.
pub(crate) fn record_event(
    services: &Services,
    scope: EventScope,
    event: EventKind,
) -> Result<(), RpcError> {
    let name = event.name();
    services
        .events()
        .append(scope, event)
        .map(|_| ())
        .map_err(|error| {
            RpcError::service(
                ServiceErrorCode::Internal,
                format!(
                    "the change was applied, but its `{name}` event could not be recorded: {error}"
                ),
            )
            .with_data(json!({"reason": "event_not_recorded", "committed": true}))
        })
}

/// Tell every window that lists show `conversation` differently now, or not at
/// all once it is deleted. A window that is not told reads it with the next
/// change, so an event that could not be stored does not fail the method.
pub(crate) fn conversation_changed(
    services: &Services,
    conversation: &str,
    workspace: Option<&str>,
) {
    let workspace = EntityId::new(workspace.unwrap_or("workspace_chat"));
    if let (Ok(workspace), Ok(conversation)) = (workspace, EntityId::new(conversation)) {
        let _ = services.events().append(
            EventScope::session(workspace, conversation),
            EventKind::ConversationChanged {},
        );
    }
}

/// Tell every window that a space is different now, or gone. As with
/// [`conversation_changed`], an event that could not be stored does not fail the
/// method.
pub(crate) fn space_changed(services: &Services, space: &str) {
    if let Ok(space_id) = EntityId::new(space) {
        let event = EventKind::SpaceChanged { space_id };
        let _ = services.events().append(EventScope::global(), event);
    }
}

/// Register every built-in and domain method.
pub(crate) fn register_all(
    router: &mut Router,
    services: &Arc<Services>,
) -> Result<(), RouterError> {
    approvals::register(router, services)?;
    artifacts::register(router, services)?;
    attachments::register(router, services)?;
    context::register(router, services)?;
    auth::register(router, services)?;
    inference::register(router, services)?;
    native::register(router, services)?;
    plugins::register(router, services)?;
    settings::register(router, services)?;
    skills::register(router, services)?;
    daemon::register(router, services)?;
    emergency::register(router, services)?;
    events::register(router, services)?;
    mcp::register(router, services)?;
    memory::register(router, services)?;
    models::register(router, services)?;
    policy::register(router, services)?;
    runtime::register(router, services)?;
    sessions::register(router, services)?;
    tools::register(router, services)?;
    update::register(router, services)?;
    vault::register(router, services)?;
    web::register(router, services)?;
    workspace::register(router, services)?;
    automations::register(router, services)?;
    cleanup::register(router, services)?;
    conversation_meta::register(router, services)?;
    remote::register(router, services)?;
    runtime_session::register(router, services)?;
    scm::register(router, services)?;
    spaces::register(router, services)?;
    terminal::register(router, services)?;
    themes::register(router, services)?;
    usage::register(router, services)?;
    worktrees::register(router, services)?;
    Ok(())
}

#[cfg(test)]
mod docs_tests;
