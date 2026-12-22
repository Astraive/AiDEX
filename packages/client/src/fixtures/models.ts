import type { RpcResult } from "../rpc";

export const networkStatus = {
  network: "online",
  offline: false,
} satisfies RpcResult<"network.status">;
export const networkOffline = {
  network: "offline",
  offline: true,
} satisfies RpcResult<"network.offline">;
