import type { RpcResult } from "../rpc";

export const checkpointList = {
  checkpoints: [],
  next_offset: null,
  offset: 0,
  total_checkpoints: 0,
  truncated: false,
} satisfies RpcResult<"checkpoint.list">;
