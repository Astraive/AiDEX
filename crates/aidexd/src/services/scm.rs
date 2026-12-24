//! Source control in a workspace, over the `scm.*` tools of `aidex-tools`.
//!
//! Reads run as inspections: read-only, in the sandbox, without events. Everything else
//! is submitted to the broker as the local user, so policy, the emergency stop, stored
//! credentials, and the audit log apply. A call policy would ask about is approved right
//! away, once: the user asked for exactly this action, and the tool refuses it when the
//! repository, the staged changes, or the push is not what the client showed. What policy
//! denies stays denied.

mod turn;

use std::{
    fmt,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak},
    thread,
    time::{Duration, Instant},
};

use aidex_broker::{
    BrokerOutcome, Origin, Principal, ToolInvocation, approvals::ApprovalResolution,
};
use aidex_core::{CancelToken, EntityId};
use aidex_events::redact_text;
use aidex_tools::{ToolError, ToolId, ToolRegistry, scm};
use serde_json::{Value, json};

use super::Services;
use crate::{
    errors::{ErrorCode, RpcError},
    methods::approvals::broker_error,
};

pub(crate) use turn::{diff as turn_diff, file as turn_file};

/// Session that calls inside the repository are recorded under.
const LOCAL_SESSION: &str = "ses_source_control";
/// Session that fetches and pushes are recorded under.
const TRANSFER_SESSION: &str = "ses_source_control_remote";

/// State of `methods/scm.rs` that outlives one call.
#[derive(Default)]
pub struct ScmService {
    reads: OnceLock<ToolRegistry>,
    /// Fetches and pushes from before the offline switch is read until they end.
    transfers: Mutex<Vec<Weak<CancelToken>>>,
}

impl fmt::Debug for ScmService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScmService").finish_non_exhaustive()
    }
}

impl ScmService {
    fn reads(&self) -> Result<&ToolRegistry, ToolError> {
        if let Some(tools) = self.reads.get() {
            return Ok(tools);
        }
        let tools = scm::read_tools()?;
        Ok(self.reads.get_or_init(|| tools))
    }

    fn transfers(&self) -> MutexGuard<'_, Vec<Weak<CancelToken>>> {
        self.transfers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

fn refusal(error: RpcError, reason: &str) -> RpcError {
    error.with_data(json!({ "reason": reason }))
}

/// An error of a tool, with its reason.
pub(crate) fn tool_error(error: &ToolError) -> RpcError {
    let message = redact_text(&error.to_string()).into_owned();
    refusal(RpcError::service(error.code(), message), error.reason())
}

/// Run the read-only `tool`.
pub(crate) fn read(
    services: &Services,
    workspace: EntityId,
    tool: &str,
    input: Value,
) -> Result<Value, RpcError> {
    let tools = services
        .domains()
        .scm
        .reads()
        .map_err(|error| tool_error(&error))?;
    services
        .native()
        .inspect_with(tools, workspace, tool, input)
        .map_err(|error| {
            let message = redact_text(&error.message).into_owned();
            refusal(RpcError::service(error.code, message), error.reason)
        })
}

/// Run `tool`, which changes something, as the local user.
pub(crate) fn change(
    services: &Services,
    workspace: EntityId,
    tool: &str,
    input: Value,
) -> Result<Value, RpcError> {
    submit(services, LOCAL_SESSION, workspace, tool, input, None)
}

/// A fetch or push that going offline ends, whatever it is doing at that moment.
pub(crate) struct Transfer(Arc<CancelToken>);

impl Transfer {
    /// Refused in offline mode.
    pub(crate) fn start(services: &Services) -> Result<Self, RpcError> {
        let transfer = Self(Arc::default());
        let mut running = services.domains().scm.transfers();
        running.retain(|other| other.strong_count() > 0);
        running.push(Arc::downgrade(&transfer.0));
        drop(running);
        // Read once `stop_transfers` can reach this call, so that it either sees the
        // switch or is stopped.
        if services.models().offline().is_offline() {
            return Err(offline("Offline mode is on. Turn it off to fetch or push."));
        }
        Ok(transfer)
    }

    pub(crate) fn run(
        self,
        services: &Services,
        workspace: EntityId,
        tool: &str,
        input: Value,
    ) -> Result<Value, RpcError> {
        let cancel = CancelToken::clone(&self.0);
        let done = submit(
            services,
            TRANSFER_SESSION,
            workspace,
            tool,
            input,
            Some(cancel),
        );
        done.map_err(|error| {
            // An emergency stop ends the call too.
            if self.0.is_cancelled() && services.models().offline().is_offline() {
                offline("Offline mode was turned on, so this did not finish.")
            } else {
                error
            }
        })
    }
}

fn offline(message: &str) -> RpcError {
    refusal(RpcError::new(ErrorCode::Unavailable, message), "offline")
}

/// [`change`] for a call that contacts a remote.
pub(crate) fn transfer(
    services: &Services,
    workspace: EntityId,
    tool: &str,
    input: Value,
) -> Result<Value, RpcError> {
    Transfer::start(services)?.run(services, workspace, tool, input)
}

/// Longest time to wait for stopped fetches and pushes to end.
const STOP_TIMEOUT: Duration = Duration::from_secs(1);

/// End every fetch and push, running or about to run. The offline switch must be on by
/// now, so that no other can start.
pub(crate) fn stop_transfers(services: &Services) {
    let stopped: Vec<Weak<CancelToken>> = services.domains().scm.transfers().drain(..).collect();
    for cancel in stopped.iter().filter_map(Weak::upgrade) {
        cancel.cancel();
    }
    // Offline mode is answered once their processes are gone, and not much later in case
    // one does not end.
    let deadline = Instant::now() + STOP_TIMEOUT;
    while stopped.iter().any(|it| it.strong_count() > 0) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
}

fn submit(
    services: &Services,
    session: &str,
    workspace: EntityId,
    tool: &str,
    input: Value,
    cancel: Option<CancelToken>,
) -> Result<Value, RpcError> {
    let internal = |error: String| RpcError::new(ErrorCode::InternalError, error);
    let session = EntityId::new(session).map_err(|error| internal(error.to_string()))?;
    let tool = ToolId::new(tool).map_err(|error| internal(error.to_string()))?;
    let broker = services.broker();
    let failed = |error| broker_error(&error);
    let mut invocation = ToolInvocation::new(session, workspace, tool, input, Origin::User);
    invocation.cancel = cancel;
    let mut outcome = broker.submit(invocation).map_err(failed)?;
    if let BrokerOutcome::PendingApproval { approval_id, .. } = &outcome {
        let once = ApprovalResolution::ApproveOnce;
        broker
            .resolve_approval(approval_id, once, &Principal::LocalUser)
            .map_err(failed)?;
        outcome = broker
            .continue_after_approval(approval_id)
            .map_err(failed)?;
    }
    match outcome {
        BrokerOutcome::Completed { output, .. } => Ok(output.content),
        BrokerOutcome::Failed { failure, .. } => Err(refusal(
            RpcError::service(failure.code, failure.message),
            &failure.reason,
        )),
        BrokerOutcome::Denied { reason, .. } => Err(refusal(
            RpcError::new(ErrorCode::PolicyDenied, reason),
            "policy_denied",
        )),
        BrokerOutcome::PendingApproval { .. } => Err(refusal(
            RpcError::new(ErrorCode::PolicyDenied, "This still needs an approval."),
            "policy_denied",
        )),
    }
}

/// Whether `tool` belongs to a method of this domain. Only the method may run it: it
/// checks the offline switch and answers approvals.
pub(crate) fn owns(tool: &str) -> bool {
    tool.starts_with("scm.")
}

/// The broker's tools: the built-in ones and those of source control that change something.
pub(super) fn broker_tools() -> Result<ToolRegistry, ToolError> {
    let mut tools = ToolRegistry::with_builtin_tools();
    scm::register_changes(&mut tools)?;
    Ok(tools)
}
