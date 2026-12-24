import type { DaemonStatus } from "../dto/daemon";

/** The daemon itself. */
export type DaemonMethods = {
  "daemon.status": { params: undefined; result: DaemonStatus };
  "daemon.ping": { params: undefined; result: { pong: true } };
};
