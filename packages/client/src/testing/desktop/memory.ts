import type { MemoryRecord } from "../../dto/memory";
import type { MemoryMethods } from "../../methods/memory";
import type { Handlers } from "../handlers";
import { msAgo, whileUnlocked, type DesktopState } from "./state";

const PROJECT = "wsp_01FINAPP";

const note = (id: string, workspace_id: string, key: string, content: string): MemoryRecord => ({
  id,
  workspace_id,
  key,
  content,
  updated_at: msAgo(60),
});

export function memoryHandlers(state: DesktopState): Handlers<MemoryMethods> {
  let memories: MemoryRecord[] = state.empty
    ? []
    : [
        note("memory_1", PROJECT, "test-command", "Run `bun test` from the repository root"),
        note("memory_2", PROJECT, "style", "No default exports"),
      ];

  return whileUnlocked<Handlers<MemoryMethods>>(state, {
    "native.memory.list": ({ workspace_id = PROJECT }) => ({
      memories: memories.filter((memory) => memory.workspace_id === workspace_id),
    }),
    "native.memory.set": ({ workspace_id = PROJECT, key, content }) => {
      const same = (memory: MemoryRecord) =>
        memory.workspace_id === workspace_id && memory.key === key;
      const id = memories.find(same)?.id ?? `memory_${key}`;
      const saved = note(id, workspace_id, key, content);
      memories = [...memories.filter((memory) => !same(memory)), saved];
      return saved;
    },
    "native.memory.delete": ({ id }) => {
      const before = memories.length;
      memories = memories.filter((memory) => memory.id !== id);
      return { deleted: memories.length < before };
    },
  });
}
