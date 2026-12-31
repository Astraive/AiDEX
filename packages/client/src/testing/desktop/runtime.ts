import type {
  RuntimeConfig,
  RuntimeDriver,
  RuntimeDriverInfo,
  WorkspaceTrust,
} from "../../dto/runtime";
import type { RuntimeMethods } from "../../methods/runtime";
import { find, refuse, type Handlers } from "../handlers";
import type { DesktopState } from "./state";

/** As `runtime.catalog` answers, with the limitations left out. */
const driver = (
  id: RuntimeDriver,
  name: string,
  protocol: string,
  command: string[],
  npm: string | null,
): RuntimeDriverInfo => ({
  driver: id,
  name,
  protocol,
  command,
  package: npm,
  modes: ["agent"],
  permission_modes:
    id === "omp" ? ["supervised", "auto_accept_edits", "full_access"] : ["full_access"],
  limitations: [
    "External runtime owns its tools; AiDEX does not intercept every tool.",
  ],
  auth_methods:
    id === "codex" ? ["native_cli", "profile_import", "codex_oauth", "vault"] : ["vault"],
});
const catalog: RuntimeDriverInfo[] = [
  driver("codex", "Codex", "codex_app_server", ["app-server"], "@openai/codex"),
  driver(
    "claude_code",
    "Claude Code",
    "claude_stream_json",
    ["--print", "--output-format", "stream-json"],
    "@anthropic-ai/claude-code",
  ),
  driver("cursor", "Cursor", "cursor_stream_json", ["--print", "--force"], null),
  driver("grok", "Grok", "acp", ["agent", "stdio"], "@xai-official/grok"),
  driver("opencode", "OpenCode", "acp", ["acp"], "opencode-ai"),
  driver("antigravity", "Antigravity", "acp", [], null),
  driver("pi", "Pi", "pi_rpc", ["--mode", "rpc"], "@earendil-works/pi-coding-agent"),
  driver("muse", "Muse", "msp", ["serve"], null),
  driver("acp", "ACP local command", "acp", [], null),
  driver("omp", "Oh My Pi", "omp_rpc", ["--mode", "rpc"], "@oh-my-pi/pi-coding-agent"),
];

export function runtimeHandlers(state: DesktopState): Handlers<RuntimeMethods> {
  let runtimes: RuntimeConfig[] = state.empty || state.scenario === "no-provider"
    ? []
    : [
        {
          id: "omp",
          driver: "omp",
          executable: "E:\\runtime\\omp\\omp.exe",
          argv: ["--mode", "rpc"],
          profile: null,
          enabled: true,
          auth: { kind: "none" },
        },
        {
          id: "codex",
          driver: "codex",
          executable: "codex",
          argv: ["app-server"],
          profile: null,
          enabled: true,
          auth: { kind: "none" },
        },
      ];
  // Runtime methods refuse a missing vault and a locked one alike.
  const open = () => {
    if (state.vault !== "unlocked")
      refuse("vault_locked", "Runtime state requires unlocked vault", { reason: "vault_locked" });
  };
  const byId = (id: string) => {
    open();
    return find(runtimes, (runtime) => runtime.id === id, "runtime configuration");
  };
  const save = (config: RuntimeConfig) => {
    open();
    runtimes = [...runtimes.filter(({ id }) => id !== config.id), config];
    return config;
  };

  // The workspaces of the mock host bring nothing for OMP to run.
  const decisions = new Map<string, Pick<WorkspaceTrust, "state" | "decided_at">>();
  const trust = (id: string, workspace_id: string): WorkspaceTrust => {
    if (byId(id).driver !== "omp")
      refuse("unavailable", "This runtime does not ask whether a workspace is trusted", {
        reason: "trust_unsupported",
      });
    const decision = decisions.get(workspace_id) ?? { state: "undecided" };
    return { id, workspace_id, digest: "0".repeat(64), items: [], ...decision };
  };

  return {
    "runtime.catalog": () => catalog,
    "runtime.list": () => {
      open();
      return { runtimes };
    },
    "runtime.config.get": ({ id }) => byId(id),
    "runtime.add": save,
    "runtime.update": save,
    "runtime.config.save": save,
    "runtime.remove": ({ id }) => {
      const removed = byId(id);
      runtimes = runtimes.filter((runtime) => runtime !== removed);
      return { removed: true };
    },
    "runtime.health": ({ id }) => {
      const installed = byId(id).driver === "omp";
      return {
        id,
        installed,
        protocol_ready: installed,
        authenticated: false,
        status: installed ? "protocol_ready_auth_unverified" : "binary_missing",
        executable_source: byId(id).executable === "bundle:omp" ? "bundle" : "configured",
        version: installed ? "18.8.7" : null,
        compatibility: installed ? "tested" : null,
        tested_version: installed ? "18.8.7" : null,
        problem: null,
        limitations: [],
      };
    },
    "runtime.models": ({ id }) => {
      byId(id);
      return { models: [{ id: "default", name: "Runtime default" }] };
    },
    "runtime.account.status": ({ id }) => ({
      id,
      driver: byId(id).driver,
      profile: null,
      authenticated: false,
      credential_present: false,
      evidence: "none",
      status: "auth_required",
    }),
    "runtime.workspace_trust.get": ({ id, workspace_id }) => trust(id, workspace_id),
    "runtime.workspace_trust.set": ({ id, workspace_id, trusted, digest }) => {
      if (digest !== trust(id, workspace_id).digest)
        refuse("conflict", "The workspace changed. Look at what it would run again.", {
          reason: "conflict",
        });
      decisions.set(workspace_id, {
        state: trusted ? "trusted" : "untrusted",
        decided_at: new Date().toISOString(),
      });
      return trust(id, workspace_id);
    },
  };
}
