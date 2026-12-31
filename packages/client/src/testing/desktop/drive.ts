// The desktop's own Tauri commands: the session drive, its daemon, and this computer.
import type { DaemonStatus } from "../../dto/daemon";
import type { DriveHealth, VolumeInfo } from "../../dto/drive";
import type { HostProfile, Probe } from "../../dto/host";
import type { BackendCapabilities } from "../../dto/sandbox";
import type { AidexStatus, DriveReport } from "../../dto/status";
import type { BridgeErrorPayload } from "../../errors";
import type { DesktopCommands } from "../../methods/desktop";
import { reject, type Handlers } from "../handlers";
import type { DesktopState } from "./state";

const GB = 1024 ** 3;
const ROOT = "E:\\";
const APP = "E:\\app\\versions\\0.1.0";

const volume: VolumeInfo = {
  root: ROOT,
  label: "AIDEX",
  filesystem: "exFAT",
  total_bytes: 256 * GB,
  free_bytes: 171 * GB,
  removable: "removable",
  system: false,
  has_aidex_manifest: true,
  schema_version: 2,
};

const health: DriveHealth = {
  writable: true,
  free_bytes: 171 * GB,
  schema_version: 2,
  current_schema_version: 2,
  migration_required: false,
  migration_advice: null,
};

export const daemonStatus: DaemonStatus = {
  state: "ready",
  pid: 18_244,
  contract_version: 2,
  version: "0.1.0",
  drive_root: "\\\\?\\E:\\",
  uptime_ms: 5_460_000,
};

const driveReport: DriveReport = {
  root: ROOT,
  source: "executable",
  health,
  health_error: null,
  volume,
  volume_error: null,
};

const at = (path: string): Probe<string> => ({ state: "available", path });
const directory = {
  available: { state: "available", path: null },
  writable: { state: "unknown" },
} as const;

export const hostProfile: HostProfile = {
  version: 1,
  os: "windows",
  architecture: "x86_64",
  logical_cpu_count: 16,
  ram_bytes: null,
  executable: `${APP}\\aidex-desktop.exe`,
  current_dir: ROOT,
  temporary_directory: "C:\\Windows\\Temp",
  temporary_filesystem: directory,
  current_directory_filesystem: directory,
  shells: [
    { name: "pwsh", result: at("C:\\Program Files\\PowerShell\\7\\pwsh.exe") },
    { name: "bash", result: { state: "unavailable" } },
  ],
  git: at("C:\\Program Files\\Git\\cmd\\git.exe"),
  rust_toolchain: { rustc: { state: "unavailable" }, cargo: { state: "unavailable" } },
  inference_runtimes: [
    { name: "ollama", result: { state: "unavailable" } },
    { name: "llama-server", result: { state: "unavailable" } },
  ],
  network: { state: "unknown" },
  gpu: { state: "unknown" },
  sandbox: { state: "unknown" },
};

export const sandbox: BackendCapabilities = {
  version: 1,
  backend: "windows_job_object",
  os: "windows",
  helper: { state: "available", path: `${APP}\\aidex-sandbox-exec.exe` },
  max_level: "brokered",
  capabilities: [
    {
      requirement: "process_tree_termination",
      enforcement: { state: "enforced", mechanism: "Job Object kill-on-close" },
    },
    {
      requirement: "process_count_limit",
      enforcement: { state: "enforced", mechanism: "Job Object active process limit" },
    },
    {
      requirement: "memory_limit",
      enforcement: { state: "enforced", mechanism: "Job Object memory limit" },
    },
    {
      requirement: "cpu_time_limit",
      enforcement: { state: "watchdog", mechanism: "supervisor", interval_ms: 250 },
    },
    {
      requirement: "wall_timeout",
      enforcement: { state: "enforced", mechanism: "parent deadline" },
    },
    {
      requirement: "env_isolation",
      enforcement: { state: "enforced", mechanism: "cleared environment plus allowlist" },
    },
    {
      requirement: "filesystem_read_confinement",
      enforcement: { state: "not_enforced", reason: "Job Objects do not confine file reads" },
    },
    {
      requirement: "filesystem_write_confinement",
      enforcement: { state: "not_enforced", reason: "Job Objects do not confine file writes" },
    },
    {
      requirement: "network_deny",
      enforcement: { state: "not_enforced", reason: "no network filter is installed" },
    },
    {
      requirement: "network_allowlist",
      enforcement: { state: "not_enforced", reason: "no enforcing egress proxy is implemented" },
    },
    {
      requirement: "ephemeral_environment",
      enforcement: { state: "not_enforced", reason: "no container or overlay is implemented" },
    },
  ],
};

const noDrive: BridgeErrorPayload = {
  code: "unavailable",
  kind: "no_drive",
  message:
    "no AiDEX drive is selected; set AIDEX_DRIVE_ROOT, run AiDEX from its drive, or choose a drive",
};

const daemonStopped: BridgeErrorPayload = {
  code: "unavailable",
  kind: "daemon_unavailable",
  message: "daemon is not running for this drive",
};

/** Refuses whatever needs a drive, or a running daemon, when the scenario has none. */
export function requireDaemon(state: DesktopState): void {
  if (state.scenario === "no-drive") reject(noDrive);
  if (state.scenario === "stopped") reject(daemonStopped);
}

function status(state: DesktopState): AidexStatus {
  if (state.scenario === "no-drive")
    return { app_version: "0.1.0", drive: { state: "none" }, daemon: { state: "no_drive" } };
  return {
    app_version: "0.1.0",
    drive: { state: "resolved", root: ROOT, source: "executable" },
    daemon:
      state.scenario === "stopped"
        ? { state: "stopped", error: daemonStopped }
        : { state: "running", status: daemonStatus, started_by_app: true },
  };
}

export function driveCommands(state: DesktopState): Handlers<DesktopCommands> {
  return {
    aidex_status: () => status(state),
    drive_status: () => (state.scenario === "no-drive" ? reject(noDrive) : driveReport),
    host_profile: () => hostProfile,
    sandbox_capabilities: () => sandbox,
    daemon_start: () => {
      if (state.scenario === "no-drive") reject(noDrive);
      if (state.scenario === "stopped")
        reject({
          code: "unavailable",
          kind: "daemon_launch",
          message: "aidexd exited with code 101 before it was ready",
        });
      return status(state);
    },
    daemon_stop: () => (state.scenario === "no-drive" ? reject(noDrive) : status(state)),
    // The one folder that is a drive is the `live` one.
    select_drive: ({ path }) => {
      if (state.scenario !== "no-drive" || path !== ROOT)
        reject({
          code: "not_found",
          kind: "missing_manifest",
          message: `${path} is not an AiDEX drive: aidex-drive.json is missing`,
        });
      state.scenario = "live";
      return status(state);
    },
    set_ui_scale: () => null,
  };
}
