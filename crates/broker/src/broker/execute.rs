//! Execution under a permit, denials, and sandbox availability checks.

use std::{sync::Arc, time::Duration};

use aidex_core::EntityId;
use aidex_events::{EventKind, RiskLevel, redact_text};
use aidex_policy::SandboxLevel;
use aidex_sandbox::MountAccess;
use aidex_tools::{ExecutionPermit, PermitIssuer, ToolContext, ToolError};

use super::{
    ActiveCall, Broker,
    conversation::{correctable, rules},
};
use crate::{
    BrokerError, BrokerOutcome, FailureStage, PermitInfo, ToolFailure, ToolInvocation,
    audit::{CallAudit, events_level, sandbox_level},
    intent::Prepared,
    launcher::{LaunchGrant, gets_network},
    workspaces::ResolvedWorkspace,
};

/// Extra lifetime of a secret handle beyond the tool's process timeout.
const HANDLE_GRACE: Duration = Duration::from_secs(30);

fn failure(error: &ToolError, stage: FailureStage) -> ToolFailure {
    ToolFailure {
        reason: error.reason().to_owned(),
        code: error.code(),
        message: redact_text(&error.to_string()).into_owned(),
        stage,
    }
}

/// The failure of a call that could not be planned.
pub(super) fn plan_failure(error: &ToolError) -> ToolFailure {
    let stage = if correctable(error) {
        FailureStage::Correctable
    } else {
        FailureStage::Refused
    };
    failure(error, stage)
}

impl Broker {
    /// Record that `prepared` was asked for, with what the policy decided about it.
    pub(super) fn requested(
        &self,
        audit: &CallAudit,
        call_id: &EntityId,
        prepared: &Prepared,
    ) -> Result<(), BrokerError> {
        audit.before(EventKind::ToolRequested {
            call_id: call_id.clone(),
            tool_id: prepared.plan.tool_id().entity_id().clone(),
            summary: prepared.plan.summary().to_owned(),
            risk: prepared.plan.risk(),
            stored_call_id: None,
        })?;
        self.record_decisions(audit, prepared)
    }

    /// Record that a call was asked for that has no plan.
    pub(super) fn rejected_request(
        &self,
        audit: &CallAudit,
        invocation: &ToolInvocation,
        call_id: &EntityId,
        risk: RiskLevel,
    ) -> Result<(), BrokerError> {
        audit.before(EventKind::ToolRequested {
            call_id: call_id.clone(),
            tool_id: invocation.tool_id.entity_id().clone(),
            summary: format!("{} (rejected before planning)", invocation.tool_id),
            risk,
            stored_call_id: None,
        })
    }

    pub(super) fn plan_failed(
        &self,
        audit: &CallAudit,
        invocation: &ToolInvocation,
        call_id: EntityId,
        risk: RiskLevel,
        failure: ToolFailure,
        requested: bool,
    ) -> Result<BrokerOutcome, BrokerError> {
        if requested {
            self.rejected_request(audit, invocation, &call_id, risk)?;
        }
        audit.after(EventKind::ToolFailed {
            call_id: call_id.clone(),
            code: failure.reason.clone(),
            message: failure.message.clone(),
            stored_call_id: None,
        })?;
        Ok(BrokerOutcome::Failed { call_id, failure })
    }

    pub(super) fn deny(
        &self,
        audit: &CallAudit,
        call_id: EntityId,
        reason: String,
        rule: String,
    ) -> Result<BrokerOutcome, BrokerError> {
        let reason = redact_text(&reason).into_owned();
        audit.before(EventKind::ToolDenied {
            call_id: call_id.clone(),
            reason: format!("{reason} [{rule}]"),
            stored_call_id: None,
        })?;
        Ok(BrokerOutcome::Denied {
            call_id,
            reason,
            rule,
        })
    }

    pub(super) fn sandbox_denied(
        &self,
        audit: &CallAudit,
        call_id: EntityId,
        prepared: &Prepared,
        reason: String,
    ) -> Result<BrokerOutcome, BrokerError> {
        audit.note(EventKind::SandboxNegotiated {
            level: events_level(required_level(prepared)),
            enforced: false,
        });
        self.deny(
            audit,
            call_id,
            format!(
                "the required `{}` sandbox cannot be enforced on this host: {reason}",
                prepared.combined.sandbox.max(SandboxLevel::Brokered)
            ),
            rules::SANDBOX_UNAVAILABLE.into(),
        )
    }

    /// Why the call's processes cannot run at the required level here, if so.
    pub(super) fn sandbox_unavailable(
        &self,
        prepared: &Prepared,
        workspace: &ResolvedWorkspace,
    ) -> Option<String> {
        let descriptor = self.registry.descriptor(prepared.plan.tool_id())?;
        let level = required_level(prepared);
        if !descriptor.risk.spawns_process {
            // In-process tools run inside the broker on their fixed, confined plan;
            // that satisfies process-isolation levels up to `restricted`, but not an
            // ephemeral environment.
            return (level >= aidex_sandbox::SandboxLevel::Ephemeral)
                .then(|| "in-process tools cannot run in an ephemeral environment".to_owned());
        }
        let needs_network = gets_network(
            prepared.plan.facts().network.is_some(),
            prepared.policy_stamp.is_some(),
        );
        self.launcher
            .check(
                level,
                &workspace.root.display_root(),
                MountAccess::ReadWrite,
                needs_network,
                self.config.tool_limits.process_timeout,
            )
            .err()
    }

    /// Run `prepared` under a permit from `issuer`. The only path to tool execution.
    pub(super) fn execute(
        &self,
        ctx: &ToolContext,
        workspace: &ResolvedWorkspace,
        prepared: Prepared,
        issuer: PermitIssuer,
        audit: &CallAudit,
    ) -> Result<BrokerOutcome, BrokerError> {
        let call_id = ctx.call_id.clone();
        let plan = &prepared.plan;
        if let Some(limit) = prepared.combined.rate_limit {
            let key = format!(
                "{}|{}|{}",
                plan.session_id(),
                plan.tool_id(),
                prepared.combined.rule
            );
            if !self.rate.try_acquire(&key, limit) {
                return self.deny(
                    audit,
                    call_id,
                    format!(
                        "rate limit reached: at most {} calls per {} s",
                        limit.max,
                        limit.per.as_secs()
                    ),
                    prepared.combined.rule.clone(),
                );
            }
        }
        if let Some(reason) = self.sandbox_unavailable(&prepared, workspace) {
            return self.sandbox_denied(audit, call_id, &prepared, reason);
        }
        let issued = match self.secrets.issue(
            &prepared.credentials,
            self.config.tool_limits.process_timeout + HANDLE_GRACE,
        ) {
            Ok(issued) => issued,
            Err(error) => {
                let failure = ToolFailure {
                    reason: "credential_unavailable".into(),
                    code: error.code(),
                    message: error.to_string(),
                    stage: FailureStage::Refused,
                };
                audit.after(EventKind::ToolFailed {
                    call_id: call_id.clone(),
                    code: failure.reason.clone(),
                    message: failure.message.clone(),
                    stored_call_id: None,
                })?;
                return Ok(BrokerOutcome::Failed { call_id, failure });
            }
        };
        for secret in &issued {
            let consumer = EntityId::new(secret.handle.consumer.to_string())
                .map_err(|error| BrokerError::internal("consumer id", error));
            let granted = consumer.and_then(|consumer| {
                audit.before(EventKind::SecretGranted {
                    handle_id: secret.handle.handle_id.clone(),
                    secret_name: secret.secret_name.as_str().to_owned(),
                    consumer,
                })
            });
            if let Err(error) = granted {
                self.secrets.revoke(&issued);
                return Err(error);
            }
        }
        let level = required_level(&prepared);
        let permit_guard = self.launcher.permit(
            plan.fingerprint(),
            LaunchGrant {
                session_id: plan.session_id().clone(),
                workspace_id: plan.workspace_id().clone(),
                level,
                secrets: issued.clone(),
                conversation: prepared.policy_stamp.is_some(),
                events: Arc::clone(audit.sink()),
            },
        );
        self.active().insert(
            call_id.clone(),
            ActiveCall {
                session_id: plan.session_id().clone(),
                cancel: ctx.cancel.clone(),
                conversation: prepared.policy_stamp.is_some(),
            },
        );
        // An emergency stop that began after the submission check still wins: the call
        // is cancelled, and the registry records that without starting it.
        if self.emergency.check().is_err() {
            ctx.cancel.cancel();
        }
        let result =
            self.registry
                .execute(ctx, plan, ExecutionPermit::for_plan(plan, issuer.clone()));
        self.active().remove(&call_id);
        drop(permit_guard);
        self.secrets.revoke(&issued);
        for secret in &issued {
            audit.note(EventKind::SecretRevoked {
                handle_id: secret.handle.handle_id.clone(),
                reason: Some("the tool call finished".into()),
            });
        }
        Ok(match result {
            Ok(output) => BrokerOutcome::Completed {
                call_id,
                output,
                permit: PermitInfo {
                    issuer,
                    sandbox: prepared.combined.sandbox.max(SandboxLevel::Brokered),
                },
            },
            Err(error) => BrokerOutcome::Failed {
                call_id,
                failure: failure(&error, FailureStage::Started),
            },
        })
    }
}

/// The isolation a call's processes need: the decision's level, at least brokered.
fn required_level(prepared: &Prepared) -> aidex_sandbox::SandboxLevel {
    sandbox_level(prepared.combined.sandbox.max(SandboxLevel::Brokered))
}
