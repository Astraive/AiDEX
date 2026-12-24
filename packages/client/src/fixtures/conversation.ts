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
      created_at: 1798087394835,
      id: "session_01MAK5RHGKCTWYC1E92PXRF441",
      locked: false,
      mode: "agent",
      model_id: "fake-model",
      pinned: false,
      provider_id: "fake",
      status: "completed",
      title: "Contract fixture",
      unread: true,
      updated_at: 1798087395150,
      workspace_id: "wsp_01MAK5RHGEPEQ6ZB007NAVVTFW",
    },
  ],
  total_sessions: 1,
  truncated: false,
} satisfies RpcResult<"conversation.list">;
export const runToolOutput = {
  content: "{\"summary\":\"wrote notes.txt (+1 -0)\",\"content\":{\"additions\":1,\"bytes\":17,\"changed\":true,\"created\":true,\"deletions\":0,\"path\":\"notes.txt\",\"sha256\":\"f1b3f55d91eb758ffc65576a7f13d4f14a49505b0f270c4ae215dc441d4933a4\"},\"diff\":{\"files\":[{\"path\":\"notes.txt\",\"kind\":\"created\",\"additions\":1,\"deletions\":0,\"unified\":\"--- /dev/null\\n+++ b/notes.txt\\n@@ -0,0 +1 @@\\n+Contract fixture\\n\",\"binary\":false,\"truncated\":false,\"before_sha256\":null,\"after_sha256\":\"f1b3f55d91eb758ffc65576a7f13d4f14a49505b0f270c4ae215dc441d4933a4\"}],\"files_omitted\":0},\"changes\":[{\"path\":\"notes.txt\",\"change\":\"created\"}],\"warnings\":[]}",
  digest: "e8578409cadf94598a42a965544e59d87162d811d5e573c58deb73a230ec65aa",
  exists: true,
  next_offset: null,
  offset: 0,
  total_bytes: 597,
  truncated: false,
  complete: true,
} satisfies RpcResult<"run.tool_output">;
