import type { CheckpointsMethods } from "../../methods/checkpoints";
import { find, pageOf, type Handlers } from "../handlers";
import { middlewareBefore } from "./conversationRecords";
import { whileUnlocked, type DesktopState } from "./state";

export function checkpointsHandlers(state: DesktopState): Handlers<CheckpointsMethods> {
  const of = (session_id: string) =>
    find(state.conversations, ({ id }) => id === session_id, "conversation").checkpoints;
  const one = (session_id: string, id: string) =>
    find(of(session_id), (checkpoint) => checkpoint.id === id, "checkpoint");

  return whileUnlocked<Handlers<CheckpointsMethods>>(state, {
    "checkpoint.list": ({ session_id, ...params }) => {
      const { items, total, page } = pageOf(of(session_id), params);
      return { checkpoints: items, total_checkpoints: total, ...page };
    },
    "checkpoint.compare": ({ session_id, id }) => {
      const checkpoint = one(session_id, id);
      return { checkpoint, current_digest: checkpoint.after_digest, conflict: false };
    },
    "checkpoint.content": ({ session_id, id }) => ({
      content: middlewareBefore,
      exists: one(session_id, id).before_present,
      offset: 0,
      next_offset: null,
      total_bytes: middlewareBefore.length,
      truncated: false,
      digest: "11".repeat(32),
    }),
    "checkpoint.restore": ({ session_id, id }) => ({ restored: one(session_id, id).path }),
  });
}
