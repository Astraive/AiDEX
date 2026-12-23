import type { UpdateStatus, VersionRef } from "../../dto/updates";
import type { UpdatesMethods } from "../../methods/updates";
import type { Handlers } from "../handlers";

const current: VersionRef = {
  version: "0.1.0",
  dir: "versions/0.1.0",
  manifest_sha256: "ab".repeat(32),
};
const KEY = "aidex-release-1";

const status: UpdateStatus = {
  target: "windows-x64",
  current,
  previous: null,
  integrity: {
    target: "windows-x64",
    installed: true,
    verified: true,
    scope: "critical",
    ...current,
    verified_files: 42,
    signature: {
      status: "verified",
      key_id: KEY,
      key_name: "AiDEX release",
      key_source: "release",
    },
    signer_key_id: KEY,
    sbom: {
      present: true,
      valid: true,
      error: null,
      summary: {
        spec_version: "1.6",
        subject: "aidex@0.1.0",
        components: 612,
        libraries: 598,
        files: 14,
        hashed: 612,
        licensed: 604,
      },
    },
    previous: null,
    pending_update: null,
    reason: null,
    error: null,
  },
  journal: null,
  pending: false,
  versions: [current.dir],
  running_dir: current.dir,
  restart_required: false,
  daemon_version: current.version,
  recovery: {
    outcome: "clean",
    update_id: null,
    operation: null,
    interrupted_state: null,
    active: null,
    restored_pointer: false,
    removed: [],
    warnings: [],
  },
  recovery_error: null,
};

export const updatesHandlers = (): Handlers<UpdatesMethods> => ({ "update.status": () => status });
