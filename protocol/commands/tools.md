# `tool.*`, `broker.approval.*`, `policy.*` and `emergency.*`

The execution broker: tools called by the local user, its approvals, the policy
that governs them, and the emergency stop. A request of the
native agent is in here too, under the id it has in `approval.*`
([conversation.md](conversation.md)); only the requests of external runtimes are not.

Transport, error codes and the other domains are in [README.md](README.md).

| Method | Params | Result |
| --- | --- | --- |
| `tool.list` | none | `{tools: [ToolDescriptor...]}` (`{id, version, description, input_schema, output_schema, risk: {action, base_risk, reads_workspace, writes_workspace, spawns_process, network, destructive, remote_write}, capabilities}`) |
| `tool.invoke` | `{session, workspace?, tool, input}` (exact session id; `workspace` defaults to the session's) | `BrokerOutcome` as the local user (`origin: user`) |
| `tool.continue` | `{approval_id}` | `BrokerOutcome` of the approved call (re-planned; single use) |
| `broker.approval.list` | `{session?, workspace?, state?, limit?}` (`state`: pending\|approved\|denied\|expired\|revoked\|cancelled; `limit` 1-500) | `{approvals: [ApprovalRecord...]}`, newest first |
| `broker.approval.show` | `{id}` | `ApprovalRecord` |
| `broker.approval.resolve` | `{id, decision: "approve_once"\|"approve_session"\|"deny"}` | `ApprovalRecord` |
| `broker.approval.revoke` | `{id, reason?}` | `ApprovalRecord` (state `revoked`) |
| `policy.show` | none | `PolicyStatus` |
| `policy.profile.set` | `{profile: "safe"\|"balanced"\|"autonomous"\|"offline_secure"}` (`offline-secure` accepted) | `PolicyStatus` (persisted; `policy.changed`) |
| `policy.reload` | none | `PolicyStatus` (policy documents re-read; `policy.changed`) |
| `policy.explain` | `{tool, input?, session?, workspace?, origin?: "agent"\|"user"}` (default workspace: the selected one; default origin `agent`) | `Explanation` (dry run: nothing executes, no approval, no event) |
| `emergency.stop` | `{reason?, lock_vault?}` | `EmergencyReport {stopped_at, reason, cancelled_approvals, revoked_approvals, cancelled_calls, terminated_processes, failed_terminations, revoked_handles, vault_locked}` (counts of the broker's own stop; `terminated_processes` and `failed_terminations` also count the external runtimes' vendor process trees and official CLI commands, and the terminals of the user, which end too ([terminal.md](terminal.md)), so a tree that could not be confirmed ended makes `failed_terminations` non-zero); every native and external run and every pending official runtime login is also cancelled (external runs before the runtime gate closes, so they settle as `cancelled`), every vendor process and official CLI command ended, and every launch parked for an approval released (its temporary home removed), and no message or resumed run starts ([conversation.md](conversation.md)) and no runtime launches (`offline_refused`) until `emergency.resume`; `lock_vault: true` locks the vault as `vault.lock` does (native runs cancelled, uploads in flight aborted, `vault.locked` recorded). The stop takes effect first: when the broker then fails (recording approvals or events) the runs, logins and processes still end and the vault still locks as asked before the error is returned |
| `emergency.resume` | none | `{resumed}` (`false` when no stop was in effect); messages are accepted and runtimes launch again |

`BrokerOutcome` is tagged by `outcome`: `{outcome: "completed", call_id, output: {summary, content, diff, changes, warnings}, permit: {issuer: {kind: policy|approval|read_only|development, ...}, sandbox}}`, `{outcome: "pending_approval", call_id, approval_id, card: ApprovalCard}`, `{outcome: "denied", call_id, reason, rule}`, or `{outcome: "failed", call_id, failure: {reason, code, message}}`. A denial or a tool failure is a result, not an error.

`ApprovalRecord` is `{approval_id, session_id, workspace_id, call_id, tool_id, state: {status: pending|approved|denied|expired|revoked|cancelled, scope?, by?: {kind: local_user|remote_device, device_id?}, at?, reason?}, card, intent_fingerprint, consumed_at?, grant?: {expires_at, active}}`; `ApprovalCard` is `{approval_id, requester: {origin: {kind: agent|user|remote|skill|adapter, ...}, agent_id?}, tool_id, action, summary, effect, workspace_id, workspace_name, session_id, risk, scope_options: [once|session], created_at, expires_at, rule, reason, sandbox, targets, command?, arguments?, secrets?: [{secret_name, consumer}], diff_preview?: {files: [{path, kind, additions, deletions, unified?, binary, truncated}], files_omitted, additions, deletions}, session_grant?, warnings?}` (no secret values; command lines and diff text are redacted).

`PolicyStatus` is `{settings: {profile, privacy, host_trust, network_mode}, effective_profile, effective_privacy, effective_network_mode, policies_dir?, document_rules, document_error?, hard_rules: [{id, verdict, description}], emergency_stop?}`.

A request of the native agent (its ids start with `approval_`) is answered with `broker.approval.resolve` as well: `approve_once` runs the call and `deny` tells the model, and the run goes on by itself, without `tool.continue` (`in_conversation`). Its `scope_options` are `once` only, so `approve_session` is `scope_not_offered`. `broker.approval.revoke` withdraws it: its run becomes `interrupted`, and `run.resume` asks again. The stored card has no details of such a request, because the approvals database is not encrypted; `list` and `show` add them while it waits and the vault is unlocked, and `resolve` returns what was answered. `arguments` is the redacted JSON (at most 4 KiB) of a call without a command line or a diff, such as one to an MCP server.

Broker errors carry `data.reason` (`emergency_stop` → -32021 `policy_denied`; `unknown_tool`, `approval_not_found`, `invocation_lost` → -32002; `approval_pending`, `already_resolved`, `already_consumed`, `intent_changed`, `in_conversation` → -32004 `conflict`; `approval_denied`, `approval_expired`, `approval_revoked`, `approval_cancelled`, `unauthorized` → -32003; `scope_not_offered`, `invalid_request` → -32001; workspace reasons as for `workspace.*`).

The tools behind `scm.*` ([scm.md](scm.md)) run through the broker too, but only for those methods: `tool.list` leaves them out and `tool.invoke` refuses them.

The daemon expires due approvals in the background, `session.cancel` also cancels the session's running calls and approvals, and daemon stop terminates managed processes.
