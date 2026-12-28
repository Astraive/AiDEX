// The mock installer host: the Tauri commands of AiDEX Setup, answered from an in-memory computer.
import type { InstallerCommands } from "../../methods/installer";
import { reject, type Handlers, type HandlerTable } from "../handlers";
import { hostProfile } from "../desktop/drive";
import { createJobs } from "./jobs";
import type { InstallerOptions } from "./options";
import { createPackages } from "./packages";
import { createTargets } from "./targets";

export type InstallerHost = {
  /** Answer one Tauri command, or throw the rejection the installer sends. */
  invoke: (command: string, args?: Record<string, unknown>) => Promise<unknown>;
  /** Commands the page asked for, in order. */
  readonly calls: readonly string[];
  /** Calls not answered yet: `0` once the page has what it asked for. */
  pending: () => number;
};

export function createInstallerHost(options: InstallerOptions = {}): InstallerHost {
  const targets = createTargets(options);
  const packages = createPackages(options, targets);
  const jobs = createJobs(options, targets, packages);
  const commands = {
    list_drives: targets.volumes,
    inspect_target: ({ target }) => targets.inspect(target),
    find_package: packages.find,
    choose_package: packages.choose,
    check_install: ({ target, package: path }) => packages.check(target, path),
    start_install: ({ target, package: path }) => jobs.start(target, path),
    install_status: ({ id }) => jobs.status(id),
    current_install: jobs.current,
    cancel_install: ({ id }) => jobs.cancel(id),
    launch_installed: ({ id }) => jobs.launch(id),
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
