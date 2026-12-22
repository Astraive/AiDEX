import type { ApprovalsMethods } from "../../methods/approvals";
import { find, pageOf, type Handlers } from "../handlers";
import { requireReadable, scopeOf } from "./conversation";
import { whileUnlocked, type DesktopState } from "./state";

export function approvalsHandlers(state: DesktopState): Handlers<ApprovalsMethods> {
  return {
    "approval.list": (params) => {
      requireReadable(state);
      const all = state.conversations
        .flatMap((session) => session.approvals)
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
      "approval.respond": ({ id, approved }) => {
        const session = find(
          state.conversations,
          ({ approvals }) => approvals.some((approval) => approval.id === id),
          "approval",
        );
        const approval = find(session.approvals, (candidate) => candidate.id === id, "approval");
        const run = find(session.runs, (candidate) => candidate.id === approval.run_id, "run");
        approval.status = approved ? "approved" : "denied";
        run.pending_call_count = Math.max(0, run.pending_call_count - 1);
        if (run.pending_call_count === 0) run.status = "running";
        state.events.emit(
          approved
            ? { type: "approval.approved", data: { approval_id: id, scope: "once" } }
            : { type: "approval.denied", data: { approval_id: id, reason: null } },
          scopeOf(session),
        );
        return run;
      },
    }),
  };
}
