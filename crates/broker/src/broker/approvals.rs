//! Approval transitions, each recorded as an `approval.*` event.

use aidex_core::EntityId;
use aidex_events::{EventKind, EventScope};

use super::{Broker, PendingCall};
use crate::{
    ApprovalRefusal, BrokerError, Principal,
    approvals::{ApprovalFilter, ApprovalRecord, ApprovalResolution, ApprovalState},
    audit::{CallAudit, events_scope},
};

/// The refusal of an answer that did not come through the request's conversation.
pub(super) fn in_conversation(approval_id: &EntityId) -> BrokerError {
    BrokerError::approval(
        approval_id,
        ApprovalRefusal::InConversation,
        "this request belongs to a conversation; answer it there",
    )
}

fn refusal_for(state: &ApprovalState) -> ApprovalRefusal {
    match state {
        ApprovalState::Pending => ApprovalRefusal::Pending,
        ApprovalState::Approved { .. } => ApprovalRefusal::AlreadyResolved,
        ApprovalState::Denied { .. } => ApprovalRefusal::Denied,
        ApprovalState::Expired { .. } => ApprovalRefusal::Expired,
        ApprovalState::Revoked { .. } => ApprovalRefusal::Revoked,
        ApprovalState::Cancelled { .. } => ApprovalRefusal::Cancelled,
    }
}

impl Broker {
    /// One approval record.
    pub fn approval(&self, approval_id: &EntityId) -> Result<ApprovalRecord, BrokerError> {
        self.store
            .get(approval_id, &self.clock.now())?
            .ok_or_else(|| {
                BrokerError::approval(approval_id, ApprovalRefusal::NotFound, "no such approval")
            })
    }

    /// Approvals matching `filter`, newest first.
    pub fn list_approvals(
        &self,
        filter: &ApprovalFilter,
    ) -> Result<Vec<ApprovalRecord>, BrokerError> {
        self.store.list(filter, &self.clock.now())
    }

    /// Decide a pending approval. Exactly one of any racing decisions (approve,
    /// deny, cancel, expire, revoke) wins; the others are refused with the winner's
    /// state. An approval whose deadline passed is expired instead.
    /// `approve_session` is accepted only when the card offered the session scope;
    /// it creates a session grant valid for the configured grant lifetime.
    pub fn resolve_approval(
        &self,
        approval_id: &EntityId,
        resolution: ApprovalResolution,
        by: &Principal,
    ) -> Result<ApprovalRecord, BrokerError> {
        if self.in_conversation(approval_id) {
            return Err(in_conversation(approval_id));
        }
        self.resolve(approval_id, resolution, by)
    }

    /// Decide a pending approval of a conversation, whose owner calls this. The owner's
    /// [`settled`](crate::ConversationHost::settled) has the last word: when it cannot
    /// record an approval, the approval is taken back and this fails.
    pub fn answer_in_conversation(
        &self,
        approval_id: &EntityId,
        approved: bool,
        by: &Principal,
    ) -> Result<ApprovalRecord, BrokerError> {
        let resolution = if approved {
            ApprovalResolution::ApproveOnce
        } else {
            ApprovalResolution::Deny
        };
        self.resolve(approval_id, resolution, by)
    }

    fn resolve(
        &self,
        approval_id: &EntityId,
        resolution: ApprovalResolution,
        by: &Principal,
    ) -> Result<ApprovalRecord, BrokerError> {
        let now = self.clock.now();
        let current = self.approval(approval_id)?;
        if let Some(scope) = resolution.scope() {
            let offered = &current.card.scope_options;
            if current.state == ApprovalState::Pending && !offered.contains(&scope) {
                let offered: Vec<&str> = offered.iter().map(|scope| scope.as_str()).collect();
                return Err(BrokerError::approval(
                    approval_id,
                    ApprovalRefusal::ScopeNotOffered,
                    format!(
                        "approving for `{scope}` is not offered (only: {})",
                        offered.join(", ")
                    ),
                ));
            }
        }
        let changed = match resolution.scope() {
            Some(scope) => {
                let grant_expires = (scope == aidex_policy::ApprovalScope::Session)
                    .then(|| {
                        let ttl = i64::try_from(self.config.session_grant_ttl.as_millis())
                            .unwrap_or(i64::MAX);
                        aidex_core::Timestamp::from_unix_millis(
                            now.unix_millis().saturating_add(ttl),
                        )
                    })
                    .transpose()
                    .map_err(|error| BrokerError::internal("grant expiry", error))?;
                self.store
                    .approve(approval_id, scope, by, &now, grant_expires.as_ref())?
                    .map(|record| {
                        let event = EventKind::ApprovalApproved {
                            approval_id: approval_id.clone(),
                            scope: events_scope(scope),
                            stored_call_id: None,
                        };
                        (record, event)
                    })
            }
            None => self.store.deny(approval_id, by, &now)?.map(|record| {
                let event = EventKind::ApprovalDenied {
                    approval_id: approval_id.clone(),
                    reason: Some(format!("denied by {by}")),
                    stored_call_id: None,
                };
                (record, event)
            }),
        };
        match changed {
            Some((record, event)) => {
                let denied = matches!(record.state, ApprovalState::Denied { .. });
                // An approved call stays held until it continues.
                let held = if denied {
                    self.pending().remove(approval_id)
                } else {
                    self.pending().get(approval_id).cloned()
                };
                let audit = self.approval_audit(&record, held.as_ref());
                if let Some(Err(reason)) = held.as_ref().map(|call| call.settled(&record))
                    && !denied
                {
                    self.pending().remove(approval_id);
                    if self
                        .store
                        .revoke(approval_id, by, &now, Some(&reason))?
                        .is_some()
                    {
                        audit.note(EventKind::ApprovalRevoked {
                            approval_id: approval_id.clone(),
                            reason: None,
                            stored_call_id: None,
                        });
                    }
                    return Err(BrokerError::approval(
                        approval_id,
                        ApprovalRefusal::Cancelled,
                        reason,
                    ));
                }
                audit.after(event)?;
                if denied {
                    self.end_call(&audit, held.as_ref(), &record);
                }
                Ok(record)
            }
            None => {
                // Lost the race, or the deadline passed: report the winner's state.
                self.expire_due()?;
                let latest = self.approval(approval_id)?;
                Err(BrokerError::approval(
                    approval_id,
                    refusal_for(&latest.state),
                    format!("the approval is already {}", latest.status()),
                ))
            }
        }
    }

    /// Revoke a pending approval, an approved approval that has not run yet, or a
    /// session grant.
    pub fn revoke_approval(
        &self,
        approval_id: &EntityId,
        by: &Principal,
        reason: Option<&str>,
    ) -> Result<ApprovalRecord, BrokerError> {
        let now = self.clock.now();
        let reason = reason
            .map(str::to_owned)
            .unwrap_or_else(|| format!("revoked by {by}"));
        match self.store.revoke(approval_id, by, &now, Some(&reason))? {
            Some(record) => {
                self.withdraw(
                    &record,
                    EventKind::ApprovalRevoked {
                        approval_id: approval_id.clone(),
                        reason: Some(reason),
                        stored_call_id: None,
                    },
                )?;
                Ok(record)
            }
            None => {
                let latest = self.approval(approval_id)?;
                Err(BrokerError::approval(
                    approval_id,
                    ApprovalRefusal::AlreadyResolved,
                    format!(
                        "a {} approval{} cannot be revoked",
                        latest.status(),
                        if latest.consumed_at.is_some() {
                            " that already ran"
                        } else {
                            ""
                        }
                    ),
                ))
            }
        }
    }

    /// Cancel a pending approval (the requester gave up, the session ended).
    pub fn cancel_approval(
        &self,
        approval_id: &EntityId,
        reason: &str,
    ) -> Result<ApprovalRecord, BrokerError> {
        let now = self.clock.now();
        match self.store.cancel(approval_id, &now, reason)? {
            Some(record) => {
                self.withdraw(
                    &record,
                    EventKind::ApprovalCancelled {
                        approval_id: approval_id.clone(),
                        stored_call_id: None,
                    },
                )?;
                Ok(record)
            }
            None => {
                let latest = self.approval(approval_id)?;
                Err(BrokerError::approval(
                    approval_id,
                    refusal_for(&latest.state),
                    format!("the approval is already {}", latest.status()),
                ))
            }
        }
    }

    /// Expire every pending approval whose deadline has passed (the daemon calls
    /// this periodically). Returns the approvals that expired, or the first error once
    /// every one of them has been withdrawn.
    pub fn expire_due(&self) -> Result<Vec<ApprovalRecord>, BrokerError> {
        let expired = self.store.expire_due(&self.clock.now())?;
        self.withdraw_all(&expired, |record| EventKind::ApprovalExpired {
            approval_id: record.approval_id.clone(),
            stored_call_id: None,
        })?;
        Ok(expired)
    }

    /// [`Self::withdraw`] each of `records` with its `event`, then return the first
    /// error: the store has already decided them all, so nothing would come back for
    /// the ones after it.
    pub(super) fn withdraw_all(
        &self,
        records: &[ApprovalRecord],
        event: impl Fn(&ApprovalRecord) -> EventKind,
    ) -> Result<(), BrokerError> {
        records
            .iter()
            .map(|record| self.withdraw(record, event(record)))
            .fold(Ok(()), Result::and)
    }

    /// Let go of the call `record` was asked for, tell its conversation, and publish
    /// `event`.
    pub(super) fn withdraw(
        &self,
        record: &ApprovalRecord,
        event: EventKind,
    ) -> Result<(), BrokerError> {
        let held = self.pending().remove(&record.approval_id);
        let audit = self.approval_audit(record, held.as_ref());
        if let Some(call) = &held {
            // The decision stands whether or not the conversation could note it.
            let _ = call.settled(record);
        }
        let recorded = audit.after(event);
        self.end_call(&audit, held.as_ref(), record);
        recorded
    }

    /// Where the events of the approval `record` go.
    fn approval_audit(&self, record: &ApprovalRecord, held: Option<&PendingCall>) -> CallAudit {
        match held {
            Some(call) => self.call_audit(&call.invocation),
            None => CallAudit::new(
                self.audit.clone(),
                EventScope::session(record.workspace_id.clone(), record.session_id.clone()),
            ),
        }
    }

    /// A conversation's call whose approval ended without an approval is over; other
    /// callers learn that when they continue it.
    fn end_call(&self, audit: &CallAudit, held: Option<&PendingCall>, record: &ApprovalRecord) {
        if held.is_some_and(|call| call.invocation.conversation.is_some()) {
            audit.note(EventKind::ToolDenied {
                call_id: record.call_id.clone(),
                reason: format!("the approval was {}", record.status()),
                stored_call_id: None,
            });
        }
    }
}
