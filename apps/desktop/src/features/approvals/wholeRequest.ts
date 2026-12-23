// Reads the rest of an approval request. `approval.list` and `conversation.get` send a request cut to a
// small size and say so (`arguments_truncated`, `preview_truncated`); `approval.arguments` and
// `approval.preview` return the stored values as JSON text, in pages.
import type { Approval, ContentChunk } from "@aidex/client/dto/sessions";
import type { RpcParams } from "@aidex/client/rpc";

/** The most of one request, arguments and preview together, that is loaded and shown. */
export const MAX_REQUEST_BYTES = 1024 * 1024;

type Part = "approval.arguments" | "approval.preview";
export type ReadPage = (method: Part, params: RpcParams<Part>) => Promise<ContentChunk>;

export type LoadedRequest =
  /** The request with its complete arguments and preview: nothing in it is cut. */
  | { fits: true; approval: Approval }
  | { fits: false };

// Why a load failed, as the end of a sentence. None of them quotes the request.
const CHANGED = "it changed while loading";
const INCOMPLETE = "part of it is missing";
const UNREADABLE = "it cannot be read";
const ABANDONED = "it is no longer shown";

const bytesOf = (text: string): number => new TextEncoder().encode(text).length;

/** Whether the request waits for a decision and arrived cut. */
export const needsLoad = (approval: Approval): boolean =>
  approval.status === "pending" && (approval.arguments_truncated || approval.preview_truncated);

/**
 * Reads what was cut of `approval` and returns the request whole. Rejects when a page fails, does not
 * follow the one before it, or reports another total or digest, when the arguments do not have the size
 * the list gave, and when the text does not parse. `wanted` is asked before each page, so a request
 * nobody looks at any more stops loading.
 */
export async function loadWholeRequest(
  approval: Approval,
  read: ReadPage,
  wanted: () => boolean = () => true,
): Promise<LoadedRequest> {
  /** The whole text of one part, or null when it is larger than `most` bytes. */
  const readText = async (method: Part, most: number): Promise<string | null> => {
    let text = "";
    let offset: number | null = 0;
    let first: ContentChunk | undefined;
    while (offset !== null) {
      if (!wanted()) throw new Error(ABANDONED);
      const page: ContentChunk = await read(method, { id: approval.id, offset });
      first ??= page;
      if (page.total_bytes !== first.total_bytes || page.digest !== first.digest) throw new Error(CHANGED);
      if (page.total_bytes > most) return null;
      const end = offset + bytesOf(page.content);
      const follows = page.next_offset === null ? end === page.total_bytes : end === page.next_offset && end > offset;
      if (!page.exists || page.offset !== offset || !follows) throw new Error(INCOMPLETE);
      text += page.content;
      offset = page.next_offset;
    }
    return text;
  };
  const parse = (text: string): unknown => {
    try {
      return JSON.parse(text);
    } catch {
      // The parser's own message quotes the text.
      throw new Error(UNREADABLE);
    }
  };

  const left = MAX_REQUEST_BYTES - approval.arguments_bytes;
  if (left < 0) return { fits: false };
  const whole: Approval = { ...approval, arguments_truncated: false, preview_truncated: false };
  // The preview first: only its first page tells whether the request fits.
  if (approval.preview_truncated) {
    const text = await readText("approval.preview", left);
    if (text === null) return { fits: false };
    whole.preview = parse(text);
  }
  if (approval.arguments_truncated) {
    const text = await readText("approval.arguments", approval.arguments_bytes);
    if (text === null || bytesOf(text) !== approval.arguments_bytes) throw new Error(CHANGED);
    whole.arguments = parse(text);
  }
  return { fits: true, approval: whole };
}
