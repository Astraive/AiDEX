// Moving attachments between a composer and the conversation they are staged in.
import { ATTACHMENT_LIST_LIMIT, type Attachment, type AttachmentList } from "@aidex/client/dto/attachments";
import { bytesToBase64, chunkRanges } from "./attachmentFiles";
import type { DraftAttachment, DraftDeps } from "./draftAttachment";

type Watch = {
  /** The attachment was taken away meanwhile. */
  isCancelled: () => boolean;
  /** What became known on the way: its digest, and how much of it is there. */
  onChange: (changes: Partial<DraftAttachment>) => void;
};

/**
 * Stages one attachment in the conversation `session`, in chunks, or by letting the daemon read a file
 * of a project. Undefined when it was cancelled, and then nothing of it is left behind.
 */
export async function uploadAttachment(
  { call, digest }: Pick<DraftDeps, "call" | "digest">,
  item: DraftAttachment,
  session: string,
  { isCancelled, onChange }: Watch,
): Promise<Attachment | undefined> {
  let uploadId: string | undefined;
  let committed: Attachment | undefined;
  const abort = () => {
    if (uploadId) void call("attachment.upload.abort", { upload_id: uploadId }).catch(() => undefined);
  };
  try {
    if (item.workspace) {
      const { workspaceId, path } = item.workspace;
      committed = await call("attachment.from_workspace", { session_id: session, workspace_id: workspaceId, path });
    } else {
      const { blob } = item;
      if (!blob) throw new Error("The file is no longer available. Remove it and attach it again.");
      const sha256 = item.sha256 ?? (await digest(blob));
      if (!item.sha256) onChange({ sha256 });
      const ticket = await call("attachment.upload.begin", {
        session_id: session,
        name: item.name,
        size: blob.size,
        sha256,
        ...(item.mime ? { mime: item.mime } : {}),
        source: item.source === "paste" ? "paste" : "file",
      });
      uploadId = ticket.upload_id;
      for (const [start, end] of chunkRanges(blob.size, ticket.chunk_bytes)) {
        if (isCancelled()) break;
        const bytes = new Uint8Array(await blob.slice(start, end).arrayBuffer());
        await call("attachment.upload.chunk", { upload_id: uploadId, offset: start, data: bytesToBase64(bytes) });
        onChange({ progress: end / blob.size });
      }
      if (!isCancelled()) committed = await call("attachment.upload.commit", { upload_id: uploadId });
    }
  } catch (caught) {
    abort();
    throw caught;
  }
  if (!isCancelled()) return committed;
  if (committed) void call("attachment.delete", { id: committed.id }).catch(() => undefined);
  else abort();
  return undefined;
}

/** The copies staged in a conversation, newest first. */
export async function stagedCopies({ call }: Pick<DraftDeps, "call">, session: string): Promise<Attachment[]> {
  const staged: Attachment[] = [];
  let offset: number | null = 0;
  while (offset !== null) {
    const page: AttachmentList = await call("attachment.list", {
      session_id: session,
      offset,
      limit: ATTACHMENT_LIST_LIMIT,
    });
    staged.push(...page.attachments.filter(({ state }) => state === "staged"));
    offset = page.next_offset !== null && page.next_offset > offset ? page.next_offset : null;
  }
  return staged;
}
