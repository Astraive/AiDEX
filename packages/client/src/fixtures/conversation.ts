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
    },
  ],
  total_sessions: 1,
  truncated: false,
} satisfies RpcResult<"conversation.list">;
