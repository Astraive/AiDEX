// The mock installer host: the Tauri commands of AiDEX Setup, answered from an in-memory computer.
import type { InstallerCommands } from "../../methods/installer";
import { reject, type Handlers, type HandlerTable } from "../handlers";
import { hostProfile } from "../desktop/drive";
import { drivesCommands } from "./drives";
import { normalTargetCommands } from "./normalTarget";
import type { InstallerOptions } from "./options";

export type InstallerHost = {
  /** Answer one Tauri command, or throw the rejection the installer sends. */
  invoke: (command: string, args?: Record<string, unknown>) => Promise<unknown>;
  /** Commands the page asked for, in order. */
  readonly calls: readonly string[];
  /** Calls not answered yet: `0` once the page has what it asked for. */
  pending: () => number;
};

export function createInstallerHost({ scenario = "live" }: InstallerOptions = {}): InstallerHost {
  const commands = {
    ...drivesCommands(scenario),
    ...normalTargetCommands(scenario),
    host_profile: () => hostProfile,
  } satisfies Handlers<InstallerCommands> as HandlerTable;
  const calls: string[] = [];
  let pending = 0;

  return {
    calls,
    pending: () => pending,
    async invoke(command, args = {}) {
      calls.push(command);
      pending += 1;
      if (scenario === "slow" && command.startsWith("init_")) return new Promise(() => undefined);
      try {
        await Promise.resolve();
        const handler = commands[command];
        if (!handler) {
          console.error(`[mock host] no answer for command ${command}`);
          return reject({
            code: "internal",
            kind: "internal",
            message: `unknown command ${command}`,
          });
        }
        return structuredClone(handler(args));
      } finally {
        pending -= 1;
      }
    },
  };
}
