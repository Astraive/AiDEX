import { call } from "@aidex/client/rpc";
import type { Checkpoint } from "@aidex/client/dto/sessions";

/** Larger than the daemon reads of a current file at once; a diff beyond it helps nobody. */
const MAX_BYTES = 512 * 1024;

export type Comparison =
  | { kind: "text"; saved: string; current: string }
  | { kind: "unreadable"; why: string };

const TOO_LARGE: Comparison = { kind: "unreadable", why: "This file is too large to compare here." };

/** The whole saved copy, which `checkpoint.content` gives in pages; `undefined` when too large. */
async function savedCopy(session_id: string, id: string): Promise<string | undefined> {
  let text = "";
  let offset: number | null = 0;
  while (offset !== null) {
    const page: Awaited<ReturnType<typeof call<"checkpoint.content">>> = await call("checkpoint.content", {
      session_id,
      id,
      offset,
    });
    if (page.total_bytes > MAX_BYTES) return undefined;
    text += page.content;
    offset = page.next_offset;
  }
  return text;
}

/**
 * The saved copy of a checkpoint and the file as it is now. `gone` says that the file no longer
 * exists, as `checkpoint.compare` found.
 */
export async function readComparison(
  sessionId: string,
  workspaceId: string,
  checkpoint: Checkpoint,
  gone: boolean,
): Promise<Comparison> {
  const saved = checkpoint.before_present ? await savedCopy(sessionId, checkpoint.id) : "";
  if (saved === undefined) return TOO_LARGE;
  if (gone) return { kind: "text", saved, current: "" };
  const file = await call("workspace.files.read", { workspace_id: workspaceId, path: checkpoint.path });
  if (file.binary) return { kind: "unreadable", why: "The file is not text now, so there is nothing to compare line by line." };
  if (file.truncated) return TOO_LARGE;
  return { kind: "text", saved, current: file.content ?? "" };
}
