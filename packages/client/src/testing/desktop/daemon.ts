import type { DaemonMethods } from "../../methods/daemon";
import type { Handlers } from "../handlers";
import { daemonStatus } from "./drive";

export function daemonHandlers(): Handlers<DaemonMethods> {
  return {
    "daemon.status": () => daemonStatus,
    "daemon.ping": () => ({ pong: true }),
  };
}
