import type { Checkpoint, CheckpointList, ContentChunk, PageParams } from "../dto/sessions";

/** File snapshots a run took before changing a project. */
export type CheckpointsMethods = {
  "checkpoint.content": {
    params: { session_id: string; id: string; offset?: number; limit?: number };
    result: ContentChunk;
  };
  "checkpoint.list": {
    params: PageParams & { session_id: string };
    result: CheckpointList;
  };
  "checkpoint.compare": {
    params: { session_id: string; id: string };
    result: {
      checkpoint: Checkpoint;
      current_digest: string;
      conflict: boolean;
    };
  };
  "checkpoint.restore": {
    params: { session_id: string; id: string; expected_digest: string };
    result: { restored: string };
  };
};
