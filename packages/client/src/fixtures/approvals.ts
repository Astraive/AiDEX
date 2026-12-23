import type { RpcParams, RpcResult } from "../rpc";

export const approvalListParams = {
  status: "pending",
  offset: 0,
  limit: 5,
} satisfies RpcParams<"approval.list">;
export const approvalList = {
  approvals: [],
  next_offset: null,
  offset: 0,
  total_approvals: 0,
  truncated: false,
} satisfies RpcResult<"approval.list">;
