// Mirrors `aidex_native_sessions::MemoryRecord` (crates/native-sessions/src/model.rs), served by the
// `native.memory.*` methods (crates/aidexd/src/methods/workspace_live.rs). Sealed at rest and
// unavailable while the vault is locked. Hand-written until schema generation exists.

/** One saved note of a project, supplied to native tasks as bounded context. */
export type MemoryRecord = {
  id: string;
  workspace_id: string;
  key: string;
  content: string;
  /** Unix milliseconds. */
  updated_at: number;
};
