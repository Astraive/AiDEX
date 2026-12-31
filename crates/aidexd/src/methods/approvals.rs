//! `broker.approval.*` methods over the execution broker's approval store, which has
//! one record for every tool call that asks: those of `tool.*` clients and those of the
//! native agent. `approval.list|respond|arguments` in `methods/native.rs` show and
//! answer the native agent's requests with what its encrypted conversation keeps of
//! them, under the same ids; answering one through either method decides the same
//! record and continues the run. (Requests of external runtimes are only there.)
//!
//! Every IPC client is the local user (authenticated loopback); remote devices
//! will resolve approvals through the remote protocol (#29), recorded with their
//! device principal.

use crate::{
    errors::{ErrorCode, RpcError},
    router::{Router, RouterError},
    rpc::{parse_params, to_result},
    services::Services,
};
use aidex_broker::{
    ApprovalRefusal, BrokerError, Principal,
    approvals::{ApprovalFilter, ApprovalResolution, ApprovalStatus},
};
use aidex_core::EntityId;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;

pub use aidex_broker::approvals::{ApprovalCard, ApprovalRecord, ApprovalState};

pub const LIST: &str = "broker.approval.list";
pub const SHOW: &str = "broker.approval.show";
pub const RESOLVE: &str = "broker.approval.resolve";
pub const REVOKE: &str = "broker.approval.revoke";

/// Params of `approval.list`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListParams {
    #[serde(default)]
    session: Option<String>,
    #[serde(default)]
    workspace: Option<String>,
    /// `pending`, `approved`, `denied`, `expired`, `revoked`, or `cancelled`.
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IdParams {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResolveParams {
    id: String,
    /// `approve_once`, `approve_session`, or `deny`.
    decision: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RevokeParams {
    id: String,
    #[serde(default)]
    reason: Option<String>,
}

/// Result of `approval.list` (newest first).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ApprovalList {
    pub approvals: Vec<ApprovalRecord>,
}

/// Map a broker error to its wire error with `data.reason`. An emergency stop is
/// `policy_denied` (-32021).
pub fn broker_error(error: &BrokerError) -> RpcError {
    let rpc = match error {
        BrokerError::Stopped { .. } => RpcError::new(ErrorCode::PolicyDenied, error.to_string()),
        _ => RpcError::service(error.code(), error.to_string()),
    };
    rpc.with_data(json!({ "reason": error.reason() }))
}

pub(crate) fn entity(field: &str, value: &str) -> Result<EntityId, RpcError> {
    EntityId::new(value.trim())
        .map_err(|error| RpcError::invalid_params(format!("{field}: {error}")))
}

/// `record` with everything it asks, for a request of a conversation that waits while
/// the vault is unlocked: the broker's database, which is not encrypted, has no details.
fn with_details(services: &Services, record: ApprovalRecord) -> ApprovalRecord {
    match services.native().request(record.approval_id.as_str()) {
        Some(card) => ApprovalRecord { card, ..record },
        None => record,
    }
}

/// Answer a request of the native agent for its run, which then continues. The result
/// says in full what was answered.
fn answer_run(
    services: &Services,
    id: &EntityId,
    decision: ApprovalResolution,
) -> Result<ApprovalRecord, RpcError> {
    let approved = match decision {
        ApprovalResolution::ApproveOnce => true,
        ApprovalResolution::Deny => false,
        ApprovalResolution::ApproveSession => {
            return Err(broker_error(&BrokerError::Approval {
                approval_id: id.clone(),
                refusal: ApprovalRefusal::ScopeNotOffered,
                message: "a conversation is asked about every call; approve this one once".into(),
            }));
        }
    };
    let asked = services.native().request(id.as_str());
    let answered = services.native().answer_approval(id.as_str(), approved);
    // The broker's record says best why an answer came too late.
    let record = services
        .broker()
        .approval(id)
        .map_err(|error| broker_error(&error))?;
    match answered {
        Ok(_) => Ok(match asked {
            Some(card) => ApprovalRecord { card, ..record },
            None => record,
        }),
        Err(error) if record.status() == ApprovalStatus::Pending => {
            Err(super::native::native_error(error))
        }
        Err(_) => services
            .broker()
            .resolve_approval(id, decision, &Principal::LocalUser)
            .map_err(|error| broker_error(&error)),
    }
}

pub(crate) fn register(router: &mut Router, services: &Arc<Services>) -> Result<(), RouterError> {
    let shared = Arc::clone(services);
    router.register(LIST, move |_context, params| {
        let params: ListParams = parse_params(params)?;
        let filter = ApprovalFilter {
            session_id: params
                .session
                .as_deref()
                .map(|id| entity("session", id))
                .transpose()?,
            workspace_id: params
                .workspace
                .as_deref()
                .map(|id| entity("workspace", id))
                .transpose()?,
            status: params
                .state
                .as_deref()
                .map(|state| {
                    state
                        .parse::<ApprovalStatus>()
                        .map_err(|error| RpcError::invalid_params(error.to_string()))
                })
                .transpose()?,
            limit: params.limit,
        };
        let approvals = shared
            .broker()
            .list_approvals(&filter)
            .map_err(|error| broker_error(&error))?
            .into_iter()
            .map(|record| with_details(&shared, record))
            .collect();
        to_result(&ApprovalList { approvals })
    })?;

    let shared = Arc::clone(services);
    router.register(SHOW, move |_context, params| {
        let params: IdParams = parse_params(params)?;
        let record = shared
            .broker()
            .approval(&entity("id", &params.id)?)
            .map_err(|error| broker_error(&error))?;
        to_result(&with_details(&shared, record))
    })?;

    let shared = Arc::clone(services);
    router.register(RESOLVE, move |_context, params| {
        let params: ResolveParams = parse_params(params)?;
        let decision: ApprovalResolution = params
            .decision
            .parse()
            .map_err(|error: BrokerError| RpcError::invalid_params(error.to_string()))?;
        let id = entity("id", &params.id)?;
        if shared.broker().in_conversation(&id) {
            return to_result(&answer_run(&shared, &id, decision)?);
        }
        let record = shared
            .broker()
            .resolve_approval(&id, decision, &Principal::LocalUser)
            .map_err(|error| broker_error(&error))?;
        to_result(&record)
    })?;

    let shared = Arc::clone(services);
    router.register(REVOKE, move |_context, params| {
        let params: RevokeParams = parse_params(params)?;
        let record = shared
            .broker()
            .revoke_approval(
                &entity("id", &params.id)?,
                &Principal::LocalUser,
                params.reason.as_deref(),
            )
            .map_err(|error| broker_error(&error))?;
        to_result(&record)
    })?;
    Ok(())
}
