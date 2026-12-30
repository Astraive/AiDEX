// What an attachment in a composer is while it waits to be sent, and what preparing one needs.
import { call as rpcCall, type RpcMethod, type RpcParams, type RpcResult } from "@aidex/client/rpc";
import {
  MAX_TEXT_ATTACHMENT_BYTES,
  type Attachment,
  type AttachmentKind,
  type AttachmentRef,
} from "@aidex/client/dto/attachments";
import type { AttachmentDraft } from "./attachmentDraft";
import { attachmentDisplayName, containsPrivateKey, fitsMessageTotal, intakeMessages, toHex } from "./attachmentFiles";
import { loadAttachmentImage, seedAttachmentImage } from "./attachmentImages";
import { prepareFile } from "./attachmentIntake";

export type DraftStatus = "processing" | "pending" | "uploading" | "ready" | "failed";
export type DraftKind = "image" | "pdf" | "text" | "file";

export type DraftAttachment = {
  /** Local key (the tray's item id); the daemon id is `attachmentId`. */
  readonly key: string;
  readonly name: string;
  /** From the bytes once prepared (`file` while unknown, e.g. a project file before it is read). */
  readonly kind: DraftKind;
  readonly size?: number;
  readonly mime?: string;
  /** `file`: picked, pasted, or dropped; `paste`: a folded text paste; `workspace`: a project file. */
  readonly source: "file" | "paste" | "workspace";
  /**
   * `processing`: being prepared; `pending`: waiting for the conversation or its turn to upload;
   * `ready`: staged in the daemon as `attachmentId`.
   */
  readonly status: DraftStatus;
  readonly progress?: number;
  readonly error?: string;
  /** A `data:image/...` URL. */
  readonly previewUrl?: string;
  /** The preview is the uploaded image itself rather than a smaller rendition. */
  readonly previewExact?: boolean;
  readonly attachmentId?: string;
  readonly dedupe?: string;
  /** The bytes to upload (kept until sent, so an expired staged copy can be uploaded again). */
  readonly blob?: Blob;
  readonly sha256?: string;
  readonly workspace?: { workspaceId: string; path: string; projectName?: string };
};

type Rpc = <M extends RpcMethod>(method: M, params: RpcParams<M>) => Promise<RpcResult<M>>;

export type DraftDeps = {
  call: Rpc;
  prepare: typeof prepareFile;
  digest: (blob: Blob) => Promise<string>;
  newKey: () => string;
  loadImage: (id: string, mime: string) => Promise<string | undefined>;
  seedImage: (id: string, src: string, mime: string, provisional: boolean) => void;
  /** Called after every change, e.g. to keep a registry of drafts by conversation. */
  onChange?: (draft: AttachmentDraft) => void;
};

async function sha256Hex(blob: Blob): Promise<string> {
  return toHex(await crypto.subtle.digest("SHA-256", await blob.arrayBuffer()));
}

export const browserDeps: DraftDeps = {
  call: rpcCall,
  prepare: prepareFile,
  digest: sha256Hex,
  newKey: () => `local-${crypto.randomUUID()}`,
  loadImage: loadAttachmentImage,
  seedImage: seedAttachmentImage,
};

/** A kind to show while a file is prepared (the bytes decide it afterwards). */
function provisionalKind(type: string, name: string): DraftKind {
  const lower = name.toLowerCase();
  if (type.startsWith("image/")) return "image";
  if (type === "application/pdf" || lower.endsWith(".pdf")) return "pdf";
  if (type.startsWith("text/")) return "text";
  return "file";
}

/** A name for a file that came without one, such as a screenshot from the clipboard. */
function fallbackName(type: string): string {
  if (type === "image/png") return "pasted-image.png";
  if (type === "image/jpeg") return "pasted-image.jpg";
  return "attachment";
}

export function kindOf(kind: AttachmentKind): DraftKind {
  return kind === "unknown" ? "file" : kind;
}

/** Why a pasted text cannot be attached next to attachments of these `sizes`. */
export function pasteProblem(name: string, text: string, bytes: number, sizes: number[]): string | undefined {
  if (bytes === 0) return intakeMessages.unreadable("pasted text");
  if (bytes > MAX_TEXT_ATTACHMENT_BYTES) return intakeMessages.pasteTooLarge;
  if (containsPrivateKey(text)) return intakeMessages.privateKey(name);
  return fitsMessageTotal(sizes, bytes) ? undefined : intakeMessages.messageTotal(name);
}

export const pastedText = (key: string, name: string, text: string, size: number): DraftAttachment => ({
  key,
  name,
  kind: "text",
  size,
  mime: "text/plain",
  source: "paste",
  status: "pending",
  blob: new Blob([text], { type: "text/plain" }),
});

/** A picked, pasted or dropped file, before it is prepared. */
export function pickedFile(key: string, { name: given, type, size }: File, dedupe: string): DraftAttachment {
  const name = attachmentDisplayName(given, fallbackName(type));
  return { key, name, kind: provisionalKind(type, name), size, source: "file", status: "processing", dedupe };
}

/** A file of a registered project, which the daemon reads itself. */
export function projectFile(
  key: string,
  workspace: { workspaceId: string; path: string; projectName?: string },
): DraftAttachment & { dedupe: string } {
  const name = attachmentDisplayName(workspace.path, "file");
  return {
    key,
    name,
    kind: provisionalKind("", name),
    source: "workspace",
    status: "pending",
    dedupe: `project\u0000${workspace.workspaceId}\u0000${workspace.path}`,
    workspace,
  };
}

/** A copy that was staged before this window knew of it. */
export const restoredAttachment = (key: string, { id, name, kind, size, mime, source }: Attachment): DraftAttachment => ({
  key,
  name,
  kind: kindOf(kind),
  size,
  mime,
  source: source === "paste" ? "paste" : "file",
  status: "ready",
  progress: 1,
  attachmentId: id,
});

/** What a message says of an attachment, once it is staged. */
export function refsOf({ status, attachmentId: id, name, kind, mime = "", size = 0 }: DraftAttachment): AttachmentRef[] {
  if (status !== "ready" || !id) return [];
  return [{ id, name, kind: kind === "file" ? "unknown" : kind, mime, size }];
}
