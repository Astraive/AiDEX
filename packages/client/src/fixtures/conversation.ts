import type { RpcParams, RpcResult } from "../rpc";

export const conversationListParams = {
  offset: 0,
  limit: 1,
} satisfies RpcParams<"conversation.list">;
export const conversationList = {
  next_offset: null,
  offset: 0,
  sessions: [
    {
      created_at: 1791828197365,
      id: "session_01M4RMGZZNSX03GPQ31B507DQN",
      locked: false,
      mode: "chat",
      model_id: "fake-model",
      pinned: false,
      provider_id: "fake",
      status: "idle",
      title: "Contract fixture",
      unread: false,
      updated_at: 1791828197365,
    },
  ],
  total_sessions: 1,
  truncated: false,
} satisfies RpcResult<"conversation.list">;
export const runToolOutput = {
  content: "complete output",
  digest: "0000000000000000000000000000000000000000000000000000000000000000",
  exists: true,
  next_offset: null,
  offset: 0,
  total_bytes: 15,
  truncated: false,
} satisfies RpcResult<"run.tool_output">;
