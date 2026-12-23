import type { RpcResult } from "../rpc";

export const authStatus = {
  account_label: null,
  error: null,
  provider_id: "chatgpt",
  state: "disconnected",
} satisfies RpcResult<"auth.status">;
