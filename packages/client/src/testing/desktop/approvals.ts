import type { ApprovalsMethods } from "../../methods/approvals";
import { find, pageOf, refuse, type Handlers } from "../handlers";
import { requireReadable } from "./conversation";
import { approvalContent, bytesOf } from "./nativeView";
import { answerCall, scopeOf } from "./runs";
import { whileUnlocked, type DesktopState } from "./state";

export function approvalsHandlers(state: DesktopState): Handlers<ApprovalsMethods> {
  const stored = (id: string) =>
    find(
      state.conversations.flatMap((session) => session.approvals),
      (approval) => approval.id === id,
      "approval",
    );
  return {
    "approval.list": (params) => {
      requireReadable(state);
      const all = state.conversations
        .flatMap((session) => session.approvals)
        // Oldest first, across conversations: ids sort by the time they were made.
        .sort((a, b) => (a.id < b.id ? -1 : 1))
        .filter(({ status }) => !params?.status || status === params.status)
        .filter(({ run_id }) => !params?.run_id || run_id === params.run_id);
      // Without an offset the last page, which holds the newest.
      const limit = params?.limit ?? 100;
      const offset = params?.offset ?? Math.max(0, all.length - limit);
      const { items, total, page } = pageOf(all, { offset, limit });
      return {
        approvals: items,
        total_approvals: total,
        ...page,
        truncated: page.truncated || offset > 0,
      };
    },
    ...whileUnlocked<Handlers<ApprovalsMethods>>(state, {
      "approval.arguments": ({ id, ...page }) => approvalContent(stored(id), "arguments", page),
      "approval.preview": ({ id, ...page }) => approvalContent(stored(id), "preview", page),
      // The answer itself, as `respond` of crates/harness/src/engine.rs gives it. What the run does
      // next comes from the chat script.
      "approval.respond": ({ id, fingerprint, approved, command_id }) => {
        if (!command_id || bytesOf(command_id) > 128)
          refuse("conflict", "approval command id is required");
        const session = find(
          state.conversations,
          ({ approvals }) => approvals.some((approval) => approval.id === id),
          "approval",
        );
        const approval = find(session.approvals, (candidate) => candidate.id === id, "approval");
        if (approval.fingerprint !== fingerprint)
          refuse("conflict", "approval fingerprint mismatch");
        const run = find(session.runs, (candidate) => candidate.id === approval.run_id, "run");
        const decision = approved ? "approved" : "denied";
        if (approval.status === decision) return run;
        if (approval.status !== "pending")
          refuse("conflict", "approval already decided differently");
        if (run.status !== "waiting_approval")
          refuse("conflict", "approval requires a waiting run");

        approval.status = decision;
        run.status = "running";
        const [first] = state.pendingCalls.get(run.id) ?? [];
        const data = { approval_id: id, ...(first ? { stored_call_id: first.call.id } : {}) };
        if (approved)
          state.events.emit(
            { type: "approval.approved", data: { ...data, scope: "once" } },
            scopeOf(session),
          );
        else {
          state.events.emit(
            { type: "approval.denied", data: { ...data, reason: null } },
            scopeOf(session),
          );
          answerCall(state, { session, run }, "Tool execution denied by user.");
        }
        return run;
      },
    }),
  };
}
