import type { CheckpointsMethods } from "../../methods/checkpoints";
import { find, pageOf, refuse, type Handlers } from "../handlers";
import { middlewareBefore } from "./conversationRecords";
import { BEFORE, bytesOf } from "./nativeView";
import { requireIdle } from "./runs";
import { whileUnlocked, type DesktopState } from "./state";

export function checkpointsHandlers(state: DesktopState): Handlers<CheckpointsMethods> {
  const byId = (session_id: string) =>
    find(state.conversations, ({ id }) => id === session_id, "conversation");
  const one = (session_id: string, id: string) =>
    find(byId(session_id).checkpoints, (checkpoint) => checkpoint.id === id, "checkpoint");

  return whileUnlocked<Handlers<CheckpointsMethods>>(state, {
    "checkpoint.list": ({ session_id, ...params }) => {
      const { items, total, page } = pageOf(byId(session_id).checkpoints, params);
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
      total_bytes: bytesOf(middlewareBefore),
      truncated: false,
      digest: BEFORE,
    }),
    "checkpoint.restore": ({ session_id, id, expected_digest }) => {
      requireIdle(byId(session_id), "restoring checkpoint");
      if (one(session_id, id).after_digest !== expected_digest)
        refuse("conflict", "checkpoint digest mismatch");
      return { restored: id };
    },
  });
}
