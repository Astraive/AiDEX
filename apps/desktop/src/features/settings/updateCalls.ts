// How screens read a failed long call (`LONG_RPC_METHODS` in `@aidex/client/rpc`, the `rpc_call_long`
// bridge command): each runs on a connection of its own with a long limit
// (`apps/desktop/src-tauri/src/bridge/connection.rs`).

/**
 * Whether a failed long call may still be running in AiDEX Core: the bridge stopped waiting or lost
 * its connection, and the daemon does not stop the work when its caller goes away. Daemon refusals
 * (bad signature, downgrade, locked, ...) are final.
 */
export function mayStillRun(error: { kind: string }): boolean {
  return error.kind === "io" || error.kind === "protocol" || error.kind === "daemon_unavailable";
}
