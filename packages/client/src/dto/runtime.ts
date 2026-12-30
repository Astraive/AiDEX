import type { CostHint } from "./models";
import type { ConversationMode, PermissionMode } from "./sessions";

/**
 * Mirrors aidex-adapters (crates/adapters/src/catalog.rs and profiles.rs) and
 * aidexd::methods::runtime. No credential values.
 */
export type RuntimeDriver =
  | "codex"
  | "claude_code"
  | "cursor"
  | "grok"
  | "opencode"
  | "antigravity"
  | "pi"
  | "muse"
  | "acp"
  | "omp";

/** Credentials stay in the vault; only the secret name and target environment variable are stored. */
export type RuntimeAuth =
  | { kind: "none" }
  | { kind: "vault"; secret_name: string; env_name: string }
  | { kind: "codex_oauth"; provider_id: string };

export type RuntimeConfig = {
  id: string;
  driver: RuntimeDriver;
  executable: string;
  argv: string[];
  profile: string | null;
  enabled: boolean;
  auth: RuntimeAuth;
};

/** `runtime.catalog` entry: what a driver speaks and what it can do. */
export type RuntimeDriverInfo = {
  driver: RuntimeDriver;
  name: string;
  protocol: string;
  command: string[];
  package: string | null;
  modes: ConversationMode[];
  permission_modes: PermissionMode[];
  limitations: string[];
  auth_methods: string[];
};

/**
 * `runtime.health` status codes. A managed Codex account's own status is reported in these codes too:
 * one the official CLI confirmed is `installed_auth_unverified` (or `ready`) with `authenticated`, any
 * other (`auth_required`, `auth_pending`, `signed_out`) is `auth_required`.
 */
export type RuntimeHealthStatus =
  | "ready"
  | "binary_missing"
  /** The OMP that came with AiDEX was changed, and is not started. */
  | "integrity_failed"
  | "auth_required"
  | "installed_auth_unverified"
  | "protocol_ready_auth_unverified";

/**
 * Where the program of a runtime was found: the runtime names it, `AIDEX_OMP` does, it came with
 * AiDEX, or it is installed on this computer. Only OMP is looked for.
 */
export type RuntimeExecutableSource = "configured" | "override" | "bundle" | "path";

/** Whether AiDEX is tested with a version of OMP. An untested one runs too. */
export type OmpCompatibility = "tested" | "untested";

export type RuntimeHealth = {
  id: string;
  installed: boolean;
  protocol_ready: boolean;
  authenticated: boolean;
  status: RuntimeHealthStatus | string;
  /** Missing in the answer of an older daemon; `null` when no program was found. */
  executable_source?: RuntimeExecutableSource | null;
  /** The version OMP says it is; `null` for other drivers, and while it was never asked. */
  version?: string | null;
  compatibility?: OmpCompatibility | null;
  /** The version of OMP this AiDEX is tested with; `null` for other drivers. */
  tested_version?: string | null;
  /**
   * What is wrong with the program, in words for a person: why it is not started, or that AiDEX has
   * to restart because it was updated.
   */
  problem?: string | null;
  limitations: string[];
};

/**
 * A model a runtime can use (`runtime.models`). Pi and OMP also say what they know about it; a fact
 * that is absent is not known.
 */
export type RuntimeModel = {
  id: string;
  name: string;
  /** Tokens the model reads at most, and tokens it writes at most. */
  context_window?: number;
  max_output_tokens?: number;
  /** Whether it reads images. */
  images?: boolean;
  /** Whether it can think before it answers. */
  reasoning?: boolean;
  /** The thinking levels it has, lowest first. */
  efforts?: string[];
  cost?: CostHint;
};

export type RuntimeInstallResult = {
  driver: RuntimeDriver;
  executable: string;
  verified_sha256: string;
};

/**
 * A managed runtime account (`runtime.account.status`, `runtime.profile.import`,
 * `runtime.login.logout`). Only Codex is supported; other drivers fail with
 * `data.reason = "auth_unsupported"`. `authenticated` needs both the official CLI's `login status`
 * success and native credential evidence: cached credentials, not proof of inference
 * entitlement. `evidence` is a stable code (`native_credential_and_cli_exit_status`,
 * `native_credential_missing`, `official_cli_login_pending`, ...). Results never carry
 * credential bytes.
 */
export type RuntimeAccountStatus = {
  id: string;
  driver: RuntimeDriver;
  profile: string | null;
  authenticated: boolean;
  credential_present: boolean;
  evidence: string;
  status: RuntimeAccountState | string;
};

export type RuntimeAccountState =
  | "authenticated_cached"
  | "auth_required"
  | "auth_pending"
  | "signed_out";

/** Where an official CLI browser login is (`runtime.login.*`). */
export type RuntimeLoginState = "pending" | "connected" | "cancelled" | "failed";

/**
 * A browser login run by the runtime's official CLI in an app-owned temporary home
 * (`runtime.login.start`, `runtime.login.status`, `runtime.login.cancel`). Poll `status` with the
 * `flow_id` until the state leaves `pending`; `error_code` is set on some failures (for example
 * `process_shutdown_failed`). `authorization_url` is what the CLI printed, once it has.
 */
export type RuntimeLoginStatus = {
  id: string;
  flow_id: string;
  state: RuntimeLoginState;
  profile: string;
  authenticated: boolean;
  authorization_url: string | null;
  message: string;
  error_code: string | null;
};

/** What a workspace would have a runtime run: `file` is one that another item names. */
export type WorkspaceTrustKind =
  | "extension"
  | "hook"
  | "tool"
  | "command"
  | "server"
  | "settings"
  | "file";

export type WorkspaceTrustItem = {
  kind: WorkspaceTrustKind;
  /** From the workspace, with `/` between names. */
  path: string;
  /** Of a server. */
  name?: string;
  /** The command line or address of a server, without credentials. */
  command?: string;
  /** For a folder of packages, how many files it has. */
  files?: number;
};

/**
 * Nothing in `items` runs unless the state is `trusted`. `undecided`: nobody decided yet.
 * `changed`: something in the list changed since the decision, so it does not count any more.
 */
export type WorkspaceTrustState = "undecided" | "trusted" | "untrusted" | "changed";

/**
 * What a workspace brings for a runtime to run and what the person decided about it
 * (`runtime.workspace_trust.get`, `runtime.workspace_trust.set`). Only OMP asks; other drivers fail
 * with `data.reason = "trust_unsupported"`.
 */
export type WorkspaceTrust = {
  id: string;
  workspace_id: string;
  state: WorkspaceTrustState;
  /** Names exactly what `items` lists. A decision has to bring it back. */
  digest: string;
  items: WorkspaceTrustItem[];
  decided_at?: string;
};

/** Runtime sessions record this placeholder provider id; the harness ignores it for external runtimes. */
export const RUNTIME_PROVIDER_ID = "runtime";
/** A runtime model id that lets the runtime use its own configured default model. */
export const RUNTIME_DEFAULT_MODEL = "default";
/** Drivers whose protocol can list models (`runtime.models`). */
export const RUNTIME_DISCOVERY_DRIVERS: readonly RuntimeDriver[] = ["codex", "pi", "omp", "muse"];
