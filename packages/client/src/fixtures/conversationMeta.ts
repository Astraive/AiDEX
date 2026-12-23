import type { RpcParams, RpcResult } from "../rpc";

export const conversationArchiveParams = {
  command_id: "archive-1",
  id: "session_01M4RMGZZNSX03GPQ31B507DQN",
} satisfies RpcParams<"conversation.archive">;
export const conversationSearch = {
  locked: false,
  matches: [
    {
      created_at: 1791828197365,
      id: "session_01M4RMGZZNSX03GPQ31B507DQN",
      locked: false,
      message_index: 0,
      mode: "chat",
      model_id: "fake-model",
      pinned: false,
      provider_id: "fake",
      snippet: "Contract fixture message",
      status: "idle",
      title: "Contract fixture",
      title_match: true,
      unread: false,
      updated_at: 1791828197365,
    },
  ],
} satisfies RpcResult<"conversation.search">;
