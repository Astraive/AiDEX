import type { RuntimeConfig, RuntimeDriver, RuntimeDriverInfo } from "../../dto/runtime";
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
  permission_modes: ["full_access"],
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
  let runtimes: RuntimeConfig[] = state.empty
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
  };
}
