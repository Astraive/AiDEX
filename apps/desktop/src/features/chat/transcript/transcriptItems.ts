// What a conversation shows, row by row: messages, thinking, tool calls, requests, and how each run
// ended. Pure functions. A row that says the same as before stays the same object, so that only what
// changed is drawn again while an answer streams in.
import {
  approvalOf,
  savedText,
  toolDetails,
  type AidexMessage,
  type AidexMetadata,
  type LiveRun,
  type ProcessOutput,
  type RunNotice,
  type RunUsage,
  type SavedText,
  type SentWith,
} from "@aidex/client/chat";
import type { QuestionRequest, Subagent, TodoPhase } from "@aidex/client/dto/events";
import type { Approval, Run } from "@aidex/client/dto/sessions";
import type { TranscriptDividerSpec } from "../continuation/transcriptDividers";
import { isBusy } from "../../../lib/threads";
import { sameValue } from "./sameValue";
import { resultOf, toolKindOf, type RunPhase, type ToolPart } from "./toolKinds";

/** What the questions of a request go by, as a row and among everything that waits for an answer. */
export const questionId = ({ request_id }: Pick<QuestionRequest, "request_id">): string => `question:${request_id}`;

export type ToolItem = {
  type: "tool";
  part: ToolPart;
  phase: RunPhase;
  /** The run that made the call, for reading what it wrote in full. */
  run?: string;
  /** What the command of the call prints while it runs. */
  live?: ProcessOutput;
};

type Item =
  | { type: "user"; text: string; saved?: SavedText; sent?: SentWith }
  | { type: "text"; text: string; saved?: SavedText; isWriting: boolean }
  | { type: "reasoning"; text: string; isWriting: boolean }
  | ToolItem
  | { type: "searches"; parts: ToolPart[]; phase: RunPhase; run?: string }
  /** `isLapsed`: its run ended, so nobody can answer it any more. */
  | { type: "approval"; approval: Approval; isLapsed: boolean }
  | { type: "notice"; notice: RunNotice }
  | { type: "process"; output: ProcessOutput; isLive: boolean }
  | { type: "todos"; phases: TodoPhase[] }
  | { type: "subagents"; subagents: Subagent[] }
  | { type: "question"; request: QuestionRequest }
  | { type: "divider"; divider: TranscriptDividerSpec }
  /** How the run of an answer ended. `text`: the whole answer, to copy it. */
  | { type: "end"; run: Run; usage?: RunUsage; text: string; isLatest: boolean };

export type TranscriptItem = Item & { key: string };

export type TranscriptInput = {
  messages: readonly AidexMessage[];
  /** The requests of the conversation. One that is open and belongs to no call shown gets its own row. */
  approvals?: readonly Approval[];
  dividers?: readonly TranscriptDividerSpec[];
};

/** Rows of tool calls, thinking and what a run says about itself sit close together. */
export function isWorkRow({ type }: TranscriptItem): boolean {
  return type === "tool" || type === "searches" || type === "reasoning" || type === "notice" || type === "process";
}

const phaseOf = ({ run }: AidexMetadata): RunPhase => (run ? (isBusy(run) ? "active" : "over") : "unknown");

/** Nobody answered the request, whether or not its run can still hear an answer. */
const isOpen = ({ status }: Approval, phase: RunPhase): boolean =>
  status === "pending" || (status === "expired" && phase === "over");

/** One key wherever the request is known from first, so its card stays and does not load it again. */
const approvalItem = (approval: Approval, isLapsed: boolean): TranscriptItem =>
  ({ key: `approval:${approval.id}`, type: "approval", approval, isLapsed });

/** The rows of an answer, without what depends on the rest of the conversation. */
function answerItems(message: AidexMessage): TranscriptItem[] {
  const metadata = message.metadata ?? {};
  const phase = phaseOf(metadata);
  const run = metadata.run?.id;
  const items: TranscriptItem[] = [];
  const add = (key: string | number, item: Item) => items.push({ key: `${message.id}:${key}`, ...item } as TranscriptItem);

  /** A run makes its calls in order, so those after one that is open have not begun. */
  let open: "waits" | "runs" | undefined;

  message.parts.forEach((part, index) => {
    const isWriting = "state" in part && part.state === "streaming";
    if (part.type === "text") {
      if (part.text.trim()) add(index, { type: "text", text: part.text, saved: savedText(part), isWriting });
    } else if (part.type === "reasoning") {
      add(index, { type: "reasoning", text: part.text, isWriting: isWriting && phase !== "over" });
    } else if (part.type === "dynamic-tool") {
      const approval = approvalOf(part);
      if (approval && isOpen(approval, phase)) {
        items.push(approvalItem(approval, phase === "over"));
        if (phase === "active") open = "waits";
        return;
      }
      const { progress } = toolDetails(part);
      // Agents that make calls side by side say so of each: one that was heard of is not in a queue.
      const isQueued = open === "waits" ? progress?.state !== "running" : open === "runs" && !progress;
      const call = { part, phase: isQueued ? ("queued" as const) : phase, run };
      if (phase === "active" && resultOf(part) === undefined) open ??= "runs";
      if (toolKindOf(part.toolName) === "web_search") addSearch(items, `${message.id}:${part.toolCallId}`, call);
      else add(part.toolCallId, { type: "tool", ...call });
    } else if (part.type === "data-notice") {
      add(part.id ?? index, { type: "notice", notice: part.data });
    } else if (part.type === "data-process") {
      addOutput(items, `${message.id}:${part.id ?? index}`, part.data, phase);
    }
  });
  addLive(add, metadata.live, phase);
  return items;
}

/** Searches in a row become one row, also while only the first of them has begun. */
function addSearch(items: TranscriptItem[], key: string, { part, phase, run }: { part: ToolPart; phase: RunPhase; run?: string }): void {
  const last = items.at(-1);
  if (last?.type === "searches" && (last.phase === phase || phase === "queued")) last.parts.push(part);
  else items.push({ key, type: "searches", parts: [part], phase, run });
}

/** What a command prints belongs to its call, whose result holds it once the command ended. */
function addOutput(items: TranscriptItem[], key: string, output: ProcessOutput, phase: RunPhase): void {
  const call = items.find((item): item is ToolItem & { key: string } => item.type === "tool" && item.part.toolCallId === output.call);
  if (call?.part.toolName === "shell_exec") {
    if (resultOf(call.part) === undefined && phase === "active")
      call.live = call.live
        ? { ...output, text: `${call.live.text}${output.text}`, truncated: call.live.truncated || output.truncated }
        : output;
    if (call.live || resultOf(call.part) !== undefined) return;
  }
  items.push({ key, type: "process", output, isLive: phase === "active" });
}

function addLive(add: (key: string, item: Item) => void, live: LiveRun | undefined, phase: RunPhase): void {
  if (live?.todos?.some(({ items }) => items.length)) add("todos", { type: "todos", phases: live.todos });
  if (live?.subagents?.length) add("subagents", { type: "subagents", subagents: live.subagents });
  if (phase !== "over")
    for (const request of live?.questions ?? []) add(questionId(request), { type: "question", request });
}

const textOf = ({ parts }: AidexMessage): string =>
  parts.flatMap((part) => (part.type === "text" && part.text.trim() ? [part.text.trim()] : [])).join("\n\n");

function userItem(message: AidexMessage): TranscriptItem {
  const text = message.parts.find((part) => part.type === "text");
  return {
    key: message.id,
    type: "user",
    text: text?.text ?? "",
    saved: text && savedText(text),
    sent: message.metadata?.sent,
  };
}

/** Where a question is in the conversation's history: its answer says so, else its own id does. */
function questionIndex(messages: readonly AidexMessage[], at: number): number | undefined {
  const next = messages[at + 1];
  const known = next?.role === "assistant" ? next.metadata?.run?.message_index : undefined;
  if (known !== undefined) return known;
  const index = /^message:(\d+)$/.exec(messages[at].id)?.[1];
  return index === undefined ? undefined : Number(index);
}

/** Rows of one message object, which the chat replaces when anything about it changes. */
const known = new WeakMap<AidexMessage, TranscriptItem[]>();

function itemsOf(message: AidexMessage): TranscriptItem[] {
  let items = known.get(message);
  if (!items) {
    items = message.role === "user" ? [userItem(message)] : answerItems(message);
    known.set(message, items);
  }
  return items;
}

function build({ messages, approvals = [], dividers = [] }: TranscriptInput): TranscriptItem[] {
  const items: TranscriptItem[] = [];
  const waiting = [...dividers].sort((a, b) => a.index - b.index);
  const addDividers = (upTo: number) => {
    while (waiting.length && waiting[0].index <= upTo) {
      const divider = waiting.shift()!;
      items.push({ key: `divider:${divider.key}`, type: "divider", divider });
    }
  };
  const last = messages.at(-1);
  messages.forEach((message, at) => {
    const index = message.role === "user" ? questionIndex(messages, at) : undefined;
    if (index !== undefined) {
      // One before the first message shown belongs to what has not been loaded yet.
      if (at === 0) while (waiting.length && waiting[0].index < index) waiting.shift();
      addDividers(index);
    }
    items.push(...itemsOf(message));
    const { run, live } = message.metadata ?? {};
    if (run && !isBusy(run))
      items.push({
        key: `${message.id}:end`,
        type: "end",
        run,
        usage: live?.usage,
        text: textOf(message),
        isLatest: message === last,
      });
  });
  const shown = new Set(items.flatMap((item) => (item.type === "approval" ? [item.approval.id] : [])));
  for (const approval of approvals)
    if (approval.status === "pending" && !shown.has(approval.id))
      items.push(approvalItem(approval, false));
  if (messages.length) addDividers(Infinity);
  return items;
}

/** The rows of a conversation. `previous`: those shown now, of which the unchanged ones are kept. */
export function transcriptItems(input: TranscriptInput, previous: readonly TranscriptItem[] = []): readonly TranscriptItem[] {
  const before = new Map(previous.map((item) => [item.key, item]));
  let isSame = true;
  const items = build(input).map((item, index) => {
    const old = before.get(item.key);
    const kept = old && sameValue(old, item) ? old : item;
    if (kept !== previous[index]) isSame = false;
    return kept;
  });
  return isSame && items.length === previous.length ? previous : items;
}
