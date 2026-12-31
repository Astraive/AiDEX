// What a conversation looks like as chat messages: one user message for each message sent, and one
// assistant message for the run that answered it, with the run's id. A saved conversation and a
// streamed run make the same messages.
import type { DynamicToolUIPart, InferUIMessageChunk, UIMessage } from "ai";
import type { AttachmentRef } from "../dto/attachments";
import type { NoticeLevel, QuestionRequest, Subagent, TodoPhase, TokenUsage } from "../dto/events";
import type { Approval, Run } from "../dto/sessions";

/** What was sent with a user message besides its text. */
export type SentWith = {
  /** Skill ids invoked with the message. */
  skills?: string[];
  attachments?: AttachmentRef[];
  web_search?: boolean;
};

/** What a run used so far. `null` is what it did not report, which is not zero. */
export type RunUsage = Record<keyof TokenUsage, number | null>;

/** Private details a run reports while it works. They are never saved. */
export type LiveRun = {
  usage?: RunUsage;
  todos?: TodoPhase[];
  subagents?: Subagent[];
  queue?: { steering: string[]; queued: string[] };
  /** Questions that wait for an answer. */
  questions?: QuestionRequest[];
};

export type AidexMetadata = {
  /** On an answer: the run that wrote it. Its `status` says how the answer ended, if it did. */
  run?: Run;
  /** On an answer that was followed as it was written. */
  live?: LiveRun;
  /** On a user message. */
  sent?: SentWith;
};

/** Something the run says about itself. */
export type RunNotice =
  | { kind: "notice"; level: NoticeLevel; message: string; source: string | null }
  | { kind: "fallback"; from: string; to: string; reason: string }
  | { kind: "retry"; attempt: number; reason: string };

/** What a process of the run printed, stdout and stderr in the order they came. */
export type ProcessOutput = {
  process_id: string;
  text: string;
  /** Only the end is kept: the start was left out. */
  truncated: boolean;
  /** The `toolCallId` of the call that ran while it printed. */
  call: string;
};

export type AidexData = { notice: RunNotice; process: ProcessOutput };
export type AidexMessage = UIMessage<AidexMetadata, AidexData>;
export type AidexPart = AidexMessage["parts"][number];
export type AidexChunk = InferUIMessageChunk<AidexMessage>;

/** Name of a call whose tool is not known: the runtime did not say, or its record was cut. */
export const UNKNOWN_TOOL = "tool";

/** Where text is saved, for `history.read`, and whether what is shown is only its start. */
export type SavedText = { index: number; bytes: number; truncated: boolean };

/** `toolMetadata` of a tool part. */
export type ToolDetails = {
  /**
   * The id the call is saved with. Other calls of the answer can have it, too, so `run.tool_output`
   * needs `result.index` with it. The part's `toolCallId` is the call's own.
   */
  call_id?: string;
  /** The saved arguments: `position` is the call's place in its message (`call_index`). */
  arguments?: SavedText & { position: number };
  result?: SavedText;
  /** What the run's events said about the call, when they were followed. */
  progress?: { state: CallState; duration_ms?: number };
  /** The live output of the part is not all of it. */
  output_truncated?: boolean;
};
export type CallState = "requested" | "running" | "completed" | "failed" | "denied";

export const toolDetails = (part: DynamicToolUIPart): ToolDetails => part.toolMetadata ?? {};

/** The request a tool part waits on, as it is saved: what `ChatSession.respond` answers. */
export function approvalOf(part: DynamicToolUIPart): Approval | undefined {
  return part.approval?.descriptor as Approval | undefined;
}

/** `providerMetadata` of a text part whose text is only the start of what is saved. */
export function savedText(part: AidexPart): SavedText | undefined {
  if (part.type !== "text") return undefined;
  return part.providerMetadata?.aidex as SavedText | undefined;
}
