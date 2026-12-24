import type { RpcParams, RpcResult } from "../rpc";

/** `update.status` on a drive with no installed bundle, right after startup recovery. */
export const updateStatus = {
  current: null,
  daemon_version: "0.1.0",
  integrity: {
    dir: null,
    error: "no AiDEX bundle is installed on this drive (`E:\\app\\current.json` does not exist)",
    installed: false,
    manifest_sha256: null,
    pending_update: null,
    previous: null,
    reason: "not_installed",
    sbom: { error: null, present: false, summary: null, valid: false },
    scope: "critical",
    signature: null,
    signer_key_id: null,
    target: "windows-x64",
    verified: false,
    verified_files: null,
    version: null,
  },
  journal: null,
  pending: false,
  previous: null,
  recovery: {
    active: null,
    interrupted_state: null,
    operation: null,
    outcome: "clean",
    removed: [],
    restored_pointer: false,
    update_id: null,
    warnings: [],
  },
  recovery_error: null,
  restart_required: false,
  running_dir: null,
  target: "windows-x64",
  versions: [],
} satisfies RpcResult<"update.status">;
export const updateCheck = {
  source: "E:\\releases\\aidex-0.2.0-windows-x64.zip",
  allow_downgrade: false,
} satisfies RpcParams<"update.check">;
