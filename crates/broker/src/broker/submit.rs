//! Submission and continuation: plan → decide → (approve) → execute.

use std::time::Duration;

use aidex_core::{EntityId, Timestamp};
use aidex_events::EventKind;
use aidex_policy::{ApprovalScope, Verdict};
use aidex_tools::{PermitIssuer, ToolContext};

use super::{
    Broker, PendingCall,
    conversation::rules,
    execute::plan_failure,
    prepare::{Planned, generate},
};
use crate::{
    ApprovalRefusal, BrokerError, BrokerOutcome, ToolInvocation,
    approvals::{ApprovalState, NewApproval, card},
    audit::{CallAudit, events_scope},
    intent::Prepared,
    workspaces::ResolvedWorkspace,
};

/// What the policy offered for an approval.
struct ApprovalRequest {
    scope_options: Vec<ApprovalScope>,
    expires_in: Duration,
}

/// Tell the owner of a conversation that its call is about to be asked about, or to run.
fn announce(
    invocation: &ToolInvocation,
    ctx: &ToolContext,
    prepared: &Prepared,
) -> Result<(), String> {
    match &invocation.conversation {
        Some(conversation) => conversation.host.planned(ctx, &prepared.plan),
        None => Ok(()),
    }
}

impl Broker {
    /// Submit a tool invocation (spec §13).
    ///
    /// Plans it (validated input, confined paths, computed facts, no side effects),
    /// builds policy intents from the plan's facts, evaluates them, and records
    /// `tool.requested` plus one `policy.decision` per intent. Then:
    /// allowed (or sandboxed) calls execute under a permit bound to the plan's
    /// fingerprint, at the decision's sandbox level or not at all; calls needing
    /// approval are matched against session grants or become a pending approval
    /// with a card; denied or rate-limited calls are recorded as `tool.denied` and
    /// never run.
    pub fn submit(&self, invocation: ToolInvocation) -> Result<BrokerOutcome, BrokerError> {
        let call_id = match &invocation.call_id {
            Some(id) => id.clone(),
            None => generate("call")?,
        };
        let audit = self.call_audit(&invocation);
        if let Err(stopped) = self.emergency.check() {
            audit.note(EventKind::ToolDenied {
                call_id,
                reason: "an emergency stop is in effect".into(),
                stored_call_id: None,
            });
            return Err(stopped);
        }
        let base_risk = self.descriptor(&invocation)?.risk.base_risk;
        let workspace = self.resolve_for(&invocation)?;
        let ctx = self.tool_context(&invocation, &call_id, &workspace, &audit);
        let prepared = match self.plan_call(&invocation, &ctx, &workspace)? {
            Planned::Ready(prepared) => *prepared,
            Planned::Refused { reason, rule } => {
                return self.refuse(&audit, &invocation, call_id, base_risk, reason, rule);
            }
            Planned::Invalid(error) => {
                let failure = plan_failure(&error);
                return self.plan_failed(&audit, &invocation, call_id, base_risk, failure, true);
            }
        };
        self.requested(&audit, &call_id, &prepared)?;
        match prepared.combined.verdict.clone() {
            Verdict::Deny => {
                let reason = prepared.combined.reason.clone();
                let rule = prepared.combined.rule.clone();
                self.deny(&audit, call_id, reason, rule)
            }
            Verdict::RequireApproval {
                scope_options,
                expires_in,
            } => {
                // A session grant is made outside the conversation, for calls whose
                // details everyone may read; it never answers for one of these.
                if invocation.conversation.is_none()
                    && scope_options.contains(&ApprovalScope::Session)
                {
                    let now = self.clock.now();
                    if let Some(grant) = self.store.find_grant(
                        &invocation.session_id,
                        &invocation.workspace_id,
                        invocation.tool_id.as_str(),
                        &prepared.grant.key,
                        &now,
                    )? {
                        audit.before(EventKind::PolicyDecision {
                            intent_id: prepared.primary().intent_id.clone(),
                            decision: aidex_events::Verdict::Allow,
                            rule: format!("session_grant:{}", grant.approval_id),
                        })?;
                        let issuer = PermitIssuer::Approval {
                            approval_id: grant.approval_id,
                        };
                        return self.execute(&ctx, &workspace, prepared, issuer, &audit);
                    }
                }
                // Never ask a human to approve something this host cannot contain.
                if let Some(reason) = self.sandbox_unavailable(&prepared, &workspace) {
                    return self.sandbox_denied(&audit, call_id, &prepared, reason);
                }
                if let Err(reason) = announce(&invocation, &ctx, &prepared) {
                    return self.deny(&audit, call_id, reason, rules::HOST.into());
                }
                let request = ApprovalRequest {
                    scope_options,
                    expires_in,
                };
                self.request_approval(invocation, call_id, &workspace, prepared, request, &audit)
            }
            Verdict::Allow | Verdict::Sandbox { .. } | Verdict::RateLimit { .. } => {
                if let Err(reason) = announce(&invocation, &ctx, &prepared) {
                    return self.deny(&audit, call_id, reason, rules::HOST.into());
                }
                let issuer = PermitIssuer::Policy {
                    rule: prepared.combined.rule.clone(),
                };
                self.execute(&ctx, &workspace, prepared, issuer, &audit)
            }
        }
    }

    /// Execute a call whose approval was granted.
    ///
    /// Re-plans the stored invocation and refuses unless the result reproduces the
    /// approved intent fingerprint (the target files, command, destination, and
    /// input are unchanged), the approval is `approved` and unused, and no
    /// emergency stop is in effect. Policy is evaluated again: a call the current
    /// policy denies is denied. Approvals are single-use: a second continuation
    /// fails with [`ApprovalRefusal::AlreadyConsumed`].
    pub fn continue_after_approval(
        &self,
        approval_id: &EntityId,
    ) -> Result<BrokerOutcome, BrokerError> {
        if self.in_conversation(approval_id) {
            return Err(super::approvals::in_conversation(approval_id));
        }
        self.continue_call(approval_id)
    }

    /// [`Self::continue_after_approval`] for a call of a conversation, whose owner alone
    /// continues it: the result belongs in the conversation. It is also refused when the
    /// policy or its settings changed since the call was asked about.
    pub fn continue_in_conversation(
        &self,
        approval_id: &EntityId,
    ) -> Result<BrokerOutcome, BrokerError> {
        self.continue_call(approval_id)
    }

    fn continue_call(&self, approval_id: &EntityId) -> Result<BrokerOutcome, BrokerError> {
        self.emergency.check()?;
        let now = self.clock.now();
        let record = self.store.get(approval_id, &now)?.ok_or_else(|| {
            BrokerError::approval(approval_id, ApprovalRefusal::NotFound, "no such approval")
        })?;
        let refusal = match &record.state {
            ApprovalState::Approved { .. } => None,
            ApprovalState::Pending => Some(ApprovalRefusal::Pending),
            ApprovalState::Denied { .. } => Some(ApprovalRefusal::Denied),
            ApprovalState::Expired { .. } => Some(ApprovalRefusal::Expired),
            ApprovalState::Revoked { .. } => Some(ApprovalRefusal::Revoked),
            ApprovalState::Cancelled { .. } => Some(ApprovalRefusal::Cancelled),
        };
        if let Some(refusal) = refusal {
            return Err(BrokerError::approval(
                approval_id,
                refusal,
                format!("the approval is {}, not approved", record.status()),
            ));
        }
        if record.consumed_at.is_some() {
            return Err(BrokerError::approval(
                approval_id,
                ApprovalRefusal::AlreadyConsumed,
                "the approved call was already executed",
            ));
        }
        let held = self.pending().get(approval_id).cloned();
        let Some(PendingCall {
            invocation,
            call_id,
            asked,
        }) = held
        else {
            return Err(BrokerError::approval(
                approval_id,
                ApprovalRefusal::InvocationLost,
                "this broker no longer holds the approved invocation (it restarted); submit it again",
            ));
        };
        let audit = self.call_audit(&invocation);
        let workspace = self.resolve_for(&invocation)?;
        let ctx = self.tool_context(&invocation, &call_id, &workspace, &audit);
        let prepared = match self.plan_call(&invocation, &ctx, &workspace)? {
            Planned::Ready(prepared) => *prepared,
            Planned::Refused { reason, rule } => {
                self.pending().remove(approval_id);
                return self.deny(&audit, call_id, reason, rule);
            }
            Planned::Invalid(error) => {
                self.pending().remove(approval_id);
                let risk = record.card.risk;
                let failure = plan_failure(&error);
                return self.plan_failed(&audit, &invocation, call_id, risk, failure, false);
            }
        };
        self.record_decisions(&audit, &prepared)?;
        let current = prepared
            .policy_stamp
            .clone()
            .map(|stamp| (stamp, prepared.combined.sandbox));
        if current != asked {
            self.pending().remove(approval_id);
            return self.deny(
                &audit,
                call_id,
                "policy changed since tool planning; request a new plan".into(),
                rules::POLICY_CHANGED.into(),
            );
        }
        if prepared.fingerprint != record.intent_fingerprint {
            if invocation.conversation.is_some() {
                self.pending().remove(approval_id);
            }
            audit.note(EventKind::ToolDenied {
                call_id,
                reason: format!("the intent changed after approval {approval_id}"),
                stored_call_id: None,
            });
            return Err(BrokerError::approval(
                approval_id,
                ApprovalRefusal::IntentChanged,
                "re-planning produced a different intent than the one approved (the targets, \
                 command, destination, or workspace state changed); submit it again for a new approval",
            ));
        }
        if prepared.combined.verdict.is_deny() {
            self.pending().remove(approval_id);
            let reason = prepared.combined.reason.clone();
            let rule = prepared.combined.rule.clone();
            return self.deny(&audit, call_id, reason, rule);
        }
        if let Err(reason) = announce(&invocation, &ctx, &prepared) {
            self.pending().remove(approval_id);
            return self.deny(&audit, call_id, reason, rules::HOST.into());
        }
        if !self.store.consume(approval_id, &now)? {
            return Err(BrokerError::approval(
                approval_id,
                ApprovalRefusal::AlreadyConsumed,
                "the approved call was already executed (or the approval was revoked)",
            ));
        }
        self.pending().remove(approval_id);
        let issuer = PermitIssuer::Approval {
            approval_id: approval_id.clone(),
        };
        self.execute(&ctx, &workspace, prepared, issuer, &audit)
    }

    fn request_approval(
        &self,
        invocation: ToolInvocation,
        call_id: EntityId,
        workspace: &ResolvedWorkspace,
        prepared: Prepared,
        request: ApprovalRequest,
        audit: &CallAudit,
    ) -> Result<BrokerOutcome, BrokerError> {
        let ApprovalRequest {
            scope_options,
            expires_in,
        } = request;
        // Lists sort requests by id, and a conversation's other requests (those of an
        // external runtime) have this prefix.
        let approval_id = generate(if invocation.conversation.is_some() {
            "approval"
        } else {
            "apr"
        })?;
        let created_at = self.clock.now();
        let expires_ms = created_at
            .unix_millis()
            .saturating_add(i64::try_from(expires_in.as_millis()).unwrap_or(i64::MAX));
        let expires_at = Timestamp::from_unix_millis(expires_ms)
            .map_err(|error| BrokerError::internal("approval expiry out of range", error))?;
        let card = card::build(
            &approval_id,
            &invocation,
            &prepared,
            workspace,
            &scope_options,
            created_at.clone(),
            expires_at.clone(),
        );
        let conversation = invocation.conversation.clone();
        // The approval database is not encrypted.
        let stored = match &conversation {
            Some(_) => card.without_details(),
            None => card.clone(),
        };
        let grant_key = scope_options
            .contains(&ApprovalScope::Session)
            .then(|| prepared.grant.key.clone());
        let summary = card.summary.clone();
        // Held before the record exists so a fast approve + continue finds it.
        self.pending().insert(
            approval_id.clone(),
            PendingCall {
                invocation,
                call_id: call_id.clone(),
                asked: prepared
                    .policy_stamp
                    .clone()
                    .map(|stamp| (stamp, prepared.combined.sandbox)),
            },
        );
        let record = match self.store.insert(
            &NewApproval {
                card: stored,
                call_id: call_id.clone(),
                fingerprint: prepared.fingerprint.clone(),
                grant_key,
            },
            &created_at,
        ) {
            Ok(record) => record,
            Err(error) => {
                self.pending().remove(&approval_id);
                return Err(error);
            }
        };
        if let Some(conversation) = &conversation
            && let Err(reason) = conversation.host.waiting(&card, &record.intent_fingerprint)
        {
            // Never announced, so nothing says that it is withdrawn either.
            let now = self.clock.now();
            self.pending().remove(&approval_id);
            self.store
                .cancel(&approval_id, &now, "withdrawn before it was asked")?;
            return self.deny(audit, call_id, reason, rules::HOST.into());
        }
        let widest = if scope_options.contains(&ApprovalScope::Session) {
            ApprovalScope::Session
        } else {
            ApprovalScope::Once
        };
        if let Err(error) = audit.before(EventKind::ApprovalCreated {
            approval_id: approval_id.clone(),
            intent_id: prepared.primary().intent_id.clone(),
            summary,
            scope: events_scope(widest),
            expires_at: Some(expires_at),
            stored_call_id: None,
        }) {
            // An unrecorded approval must not be actionable.
            let cancelled = self
                .store
                .cancel(&approval_id, &self.clock.now(), "audit failure");
            let held = self.pending().remove(&approval_id);
            if let (Ok(Some(record)), Some(held)) = (cancelled, held) {
                let _ = held.settled(&record);
            }
            return Err(error);
        }
        Ok(BrokerOutcome::PendingApproval {
            call_id,
            approval_id,
            card: Box::new(card),
        })
    }
}
