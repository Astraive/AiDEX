import type { MemoryRecord } from "../dto/memory";

/** Notes saved per project and given to native tasks. */
export type MemoryMethods = {
  "native.memory.list": { params: { workspace_id?: string }; result: { memories: MemoryRecord[] } };
  /** Adds a note, or replaces the one with the same `key`. */
  "native.memory.set": {
    params: { workspace_id?: string; key: string; content: string };
    result: MemoryRecord;
  };
  "native.memory.delete": {
    params: { workspace_id?: string; id: string };
    result: { deleted: boolean };
  };
};
