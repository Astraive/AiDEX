// Turns "this is what the answer shows now" into the stream chunks that get it there.
import type { DynamicToolUIPart } from "ai";
import type { AidexChunk, AidexPart } from "./messages";

const same = (a: unknown, b: unknown): boolean => a === b || JSON.stringify(a) === JSON.stringify(b);

type Written = Extract<AidexPart, { type: "text" | "reasoning" }>;
const isWritten = (part: AidexPart): part is Written =>
  part.type === "text" || part.type === "reasoning";

/** Whether chunks can take `part` to `next`; they cannot take anything back. */
function leadsTo(part: AidexPart, next: AidexPart): boolean {
  if (part === next) return true;
  if (isWritten(part) && isWritten(next))
    return (
      part.type === next.type &&
      (part.state === "done"
        ? next.state === "done" && part.text === next.text
        : next.text.startsWith(part.text))
    );
  if (part.type === "dynamic-tool" && next.type === "dynamic-tool")
    return (
      part.toolCallId === next.toolCallId &&
      (part.approval === undefined || part.approval.id === next.approval?.id)
    );
  return "id" in part && "id" in next && part.type === next.type && part.id === next.id;
}

/** Every chunk of a call, in order. Sending one again puts its values in place of the last ones. */
function toolChunks(part: DynamicToolUIPart): AidexChunk[] {
  const { toolCallId, toolName, input, toolMetadata, approval, state } = part;
  const chunks: AidexChunk[] = [
    {
      type: "tool-input-available",
      toolCallId,
      toolName,
      input,
      toolMetadata,
      dynamic: true,
      providerExecuted: true,
    },
  ];
  if (approval) {
    const { id: approvalId, descriptor, approved, reason } = approval;
    chunks.push({
      type: "tool-approval-request",
      approvalId,
      toolCallId,
      approvalDescriptor: descriptor,
    });
    if (approved !== undefined)
      chunks.push({
        type: "tool-approval-response",
        approvalId,
        approved,
        ...(reason === undefined ? {} : { reason }),
      });
  }
  if (state === "output-available")
    chunks.push({
      type: "tool-output-available",
      toolCallId,
      output: part.output,
      ...(part.preliminary ? { preliminary: true } : {}),
    });
  if (state === "output-error")
    chunks.push({ type: "tool-output-error", toolCallId, errorText: part.errorText });
  if (state === "output-denied") chunks.push({ type: "tool-output-denied", toolCallId });
  return chunks;
}

function textChunks(id: string, part: Written | undefined, next: Written): AidexChunk[] {
  const { type } = next;
  const delta = next.text.slice(part?.text.length ?? 0);
  const ends = next.state === "done" && part?.state !== "done";
  return [
    ...(part ? [] : [{ type: `${type}-start`, id } as const]),
    ...(delta ? [{ type: `${type}-delta`, id, delta } as const] : []),
    ...(ends ? [{ type: `${type}-end`, id } as const] : []),
  ];
}

function chunksTo(id: string, part: AidexPart | undefined, next: AidexPart): AidexChunk[] {
  if (part === next) return [];
  if (isWritten(next)) return textChunks(id, part as Written | undefined, next);
  if (next.type === "dynamic-tool") {
    const before = part ? toolChunks(part as DynamicToolUIPart) : [];
    const after = toolChunks(next);
    const changed = after.findIndex((chunk, at) => !same(chunk, before[at]));
    if (changed !== -1) return after.slice(changed);
    return before.length > after.length ? after : [];
  }
  return same(part, next) ? [] : [next as AidexChunk];
}

export class PartWriter {
  #parts: AidexPart[] = [];

  /** The chunks that take the answer from what was written last to `parts`. */
  write(parts: AidexPart[]): AidexChunk[] {
    const chunks: AidexChunk[] = [];
    // The answer is one step, so this takes back all of its parts.
    if (this.#parts.some((part, at) => !parts[at] || !leadsTo(part, parts[at]))) {
      chunks.push({ type: "reset-step" });
      this.#parts = [];
    }
    parts.forEach((part, at) => chunks.push(...chunksTo(String(at), this.#parts[at], part)));
    this.#parts = parts;
    return chunks;
  }
}
