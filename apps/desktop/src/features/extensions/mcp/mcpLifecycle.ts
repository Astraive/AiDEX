// What the server detail offers while a start runs. Starting, restarting, and listing tools can take
// minutes (a first `npx` run downloads packages); each call answers only once the server is up, so the
// page follows `mcp.list` meanwhile and keeps Stop within reach.
import type { McpStatus } from "@aidex/client/dto/mcp";

/** How often `mcp.list` is read while a server is starting. */
export const STARTING_POLL_MS = 1500;

/** The change in flight in the detail pane, apart from Stop, which has its own state. */
export type ServerChange = "start" | "restart" | "tools" | "remove";

export type ServerControls = {
  /** A call that may be starting the server is in flight. */
  startSent: boolean;
  /** Restart takes the place of Start. */
  offersRestart: boolean;
  offersStop: boolean;
  stopDisabled: boolean;
  /** Start, Restart, and the tool list wait for whatever is running. */
  othersDisabled: boolean;
};

export function serverControls(input: {
  status: McpStatus;
  busy: ServerChange | null;
  stopping: boolean;
}): ServerControls {
  const { status, busy, stopping } = input;
  const live = status === "running" || status === "starting";
  const startSent = busy === "start" || busy === "restart" || busy === "tools";
  return {
    startSent,
    offersRestart: live,
    offersStop: live || startSent,
    stopDisabled: stopping || busy === "remove",
    othersDisabled: stopping || busy !== null,
  };
}

/**
 * Runs a start. When a stop was sent after it, its failure only says that the stop worked, so it
 * resolves with `undefined` instead.
 */
export async function unlessStopped<T>(
  stopsSent: () => number,
  start: () => Promise<T>,
): Promise<T | undefined> {
  const before = stopsSent();
  try {
    return await start();
  } catch (caught) {
    if (stopsSent() !== before) return undefined;
    throw caught;
  }
}
