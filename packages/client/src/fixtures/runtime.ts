import type { RpcParams, RpcResult } from "../rpc";

/** An OMP runtime whose executable is `omp`, with `AIDEX_OMP` set. */
export const runtimeHealthOmp = {
  id: "omp",
  installed: true,
  protocol_ready: true,
  authenticated: false,
  status: "protocol_ready_auth_unverified",
  executable_source: "override",
  version: "18.8.7",
  compatibility: "tested",
  tested_version: "18.8.7",
  problem: null,
  limitations: [
    "External runtime owns its tools; AiDEX does not intercept every tool. Full access runs as the current user with a terminable process tree, without filesystem or network confinement.",
    "CLI auth readiness requires a supported account/status response; binary presence alone is not authentication.",
    "Only agent/full_access is currently selectable; vendor-specific confined modes require a verified enforcement probe.",
    "OMP can ask before it runs a tool, but AiDEX does not show those requests yet, so tools run without asking.",
    "A project's extensions, hooks, tools, commands, MCP servers and OMP settings, and OMP's subagents, stay off until you trust the workspace. The app has no way to do that yet, so for now they are off.",
    "Project plugins, background commands and services, the language server, the debugger and the Cursor model provider are off for now.",
  ],
} satisfies RpcResult<"runtime.health">;

const seen = {
  id: "omp",
  workspace_id: "wsp_01MAJMPQ97AK36HRRP67ATF1Q0",
  digest: "6f9031c8f7fe6ee253255a9fcd44e139f5afbc24ae7fe3d7a7d81f413ae49855",
} as const;
/** A hook that imports a module, and a server that starts a script. */
const items = [
  { kind: "hook", path: ".omp/hooks/pre/bash.ts" },
  { kind: "server", path: ".mcp.json", name: "notes", command: "python3 server/notes.py" },
  { kind: "file", path: "lib/note.ts" },
  { kind: "file", path: "server/notes.py" },
] satisfies RpcResult<"runtime.workspace_trust.get">["items"];

export const runtimeWorkspaceTrustGet = {
  ...seen,
  state: "undecided",
  items,
} satisfies RpcResult<"runtime.workspace_trust.get">;
export const runtimeWorkspaceTrustSetParams = {
  ...seen,
  trusted: true,
} satisfies RpcParams<"runtime.workspace_trust.set">;
export const runtimeWorkspaceTrustSet = {
  ...seen,
  state: "trusted",
  items,
  decided_at: "2026-12-23T23:45:20.608Z",
} satisfies RpcResult<"runtime.workspace_trust.set">;
