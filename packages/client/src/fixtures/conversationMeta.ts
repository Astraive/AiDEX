import type { RpcParams, RpcResult } from "../rpc";

export const conversationArchiveParams = {
  command_id: "archive-1",
  id: "session_01MAK5RHGKCTWYC1E92PXRF441",
} satisfies RpcParams<"conversation.archive">;
export const conversationSearch = {
  locked: false,
  matches: [
    {
      created_at: 1798087394835,
      id: "session_01MAK5RHGKCTWYC1E92PXRF441",
      locked: false,
      message_index: 0,
      mode: "agent",
      model_id: "fake-model",
      pinned: false,
      provider_id: "fake",
      snippet: "Contract fixture message",
      status: "completed",
      title: "Contract fixture",
      title_match: true,
      unread: true,
      updated_at: 1798087395150,
      workspace_id: "wsp_01MAK5RHGEPEQ6ZB007NAVVTFW",
    },
  ],
} satisfies RpcResult<"conversation.search">;
