// A saved conversation as chat messages.
import { ATTACHMENT_ONLY_CONTENT } from "../dto/attachments";
import type { Approval, Message, Run, SessionDetail, ToolCall } from "../dto/sessions";
import type { AidexMessage, AidexPart, SavedText } from "./messages";
import { approvalPart, isUnstarted, savedCallPart, type SavedCall } from "./toolParts";

/** What is saved of one answer, in order. Calls stay with the message that made them. */
export type SavedItem =
  | { kind: "text"; text: string; cut?: SavedText }
  | { kind: "call"; saved: SavedCall }
  | { kind: "approval"; approval: Approval };

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** Whether `asked` has everything `given` says. The daemon adds the defaults and changes nothing. */
function holds(asked: unknown, given: unknown): boolean {
  if (Array.isArray(given))
    return (
      Array.isArray(asked) &&
      asked.length === given.length &&
      given.every((value, at) => holds(asked[at], value))
    );
  if (isRecord(given))
    return isRecord(asked) && Object.entries(given).every(([key, value]) => holds(asked[key], value));
  return (asked ?? null) === given;
}

/** Whether a request is for what a call does. `undefined`: not all of the arguments are known. */
export function isFor(
  approval: Approval,
  call: Pick<ToolCall, "name" | "arguments" | "arguments_truncated"> | undefined,
): boolean | undefined {
  if (!call) return undefined;
  if (approval.tool_name !== call.name) return false;
  if (approval.arguments_truncated || call.arguments_truncated) return undefined;
  try {
    return holds(approval.arguments, JSON.parse(call.arguments));
  } catch {
    return undefined;
  }
}

/** What is known of the call a request was made for. */
export type Asked = {
  /** The id its events name (`stored_call_id`), which other calls of the answer can have, too. */
  named?: string;
  /** The `SavedCall.id` it was found with before. */
  call?: string;
  /** The last message there was while it was open and its call was not among those shown. */
  after?: number;
};

/**
 * The call a request was made for, among those it can be for by their id. A run handles its calls
 * in order and waits on the first without a result, so that one has the open request, unless it
 * does something else than what was asked. An answered request belongs to the first call with the
 * same arguments, or, when those were cut, to the only call it can be for.
 */
function callOf(
  approval: Approval,
  calls: readonly SavedCall[],
  isAllShown: boolean,
): SavedCall | undefined {
  if (approval.status === "pending") {
    const open = calls.filter((saved) => !saved.result && !saved.approval);
    if (open.length && isFor(approval, open[0].call) !== false) return open[0];
    return open.find(({ call }) => isFor(approval, call));
  }
  const begun = calls.filter(({ result }) => !isUnstarted(result));
  const same = begun.find((saved) => !saved.approval && isFor(approval, saved.call));
  if (same || !isAllShown) return same;
  const [only, ...others] = begun.filter(({ call }) => isFor(approval, call) !== false);
  return only?.call && !only.approval && !others.length ? only : undefined;
}

/**
 * Gives each call the request made for it, and returns the requests that belong to none.
 * `isAllShown`: no call is left that the view does not show.
 */
function matchApprovals(
  calls: readonly SavedCall[],
  approvals: readonly Approval[],
  asked: ReadonlyMap<string, Asked>,
  isAllShown: boolean,
): Approval[] {
  let left = [...approvals];
  const match = (find: (approval: Approval, about: Asked, can: SavedCall[]) => SavedCall | undefined) => {
    left = left.filter((approval) => {
      const about = asked.get(approval.id) ?? {};
      const isNamed = ({ stored }: SavedCall) => about.named === undefined || about.named === stored;
      const saved = find(approval, about, calls.filter(isNamed));
      if (saved) saved.approval = approval;
      return !saved;
    });
  };
  // Never shown on a call that does something else than what is asked for.
  const canHave = (saved: SavedCall | undefined, approval: Approval) =>
    saved && !saved.approval && isFor(approval, saved.call) !== false ? saved : undefined;

  // Those whose call was found before come first: no other request can be for it.
  match((_, about, can) => can.find(({ id }) => id === about.call));
  // The run waited for this one, so the next result is what came of it.
  match((approval, { after = Infinity }, can) =>
    canHave(can.find(({ result }) => result && result.original_index > after), approval),
  );
  match((approval, _, can) => callOf(approval, can, isAllShown));
  // The arguments of an answered request can be cut. It is for the last call with the id it names.
  left.reverse();
  match((approval, { named }, can) =>
    isAllShown && named !== undefined && approval.status !== "pending"
      ? can.findLast((saved) => !isUnstarted(saved.result) && canHave(saved, approval))
      : undefined,
  );
  return left.reverse();
}

/**
 * An id of its own for a call. The one it is saved with is not: a provider can give it again in
 * every message, and the daemon does when a provider gives none.
 */
function idOf(
  { stored, index, position }: Omit<SavedCall, "id">,
  taken: ReadonlyMap<string, unknown>,
): string {
  let id = stored ?? `result:${index}`;
  while (taken.has(id)) id += `:${index}.${position}`;
  return id;
}

/**
 * The items of the answer `messages` hold, with the requests of its run. `asked` holds what is known
 * already of the calls of those requests, by the ids of the requests.
 */
export function savedItems(
  messages: readonly Message[],
  approvals: readonly Approval[],
  asked: ReadonlyMap<string, Asked> = new Map(),
): SavedItem[] {
  const items: SavedItem[] = [];
  const calls = new Map<string, SavedCall>();
  /** The calls of the last message that made any. All before them had their results by then. */
  let newest: SavedCall[] = [];
  /** How many calls of that message the view leaves out, and have no result yet. */
  let hidden = 0;
  const add = (made: Omit<SavedCall, "id">): SavedCall => {
    const saved = { ...made, id: idOf(made, calls) };
    calls.set(saved.id, saved);
    items.push({ kind: "call", saved });
    return saved;
  };
  for (const message of messages) {
    const { role, content, original_index: index } = message;
    if (role === "assistant") {
      if (content)
        items.push({
          kind: "text",
          text: content,
          ...(message.content_truncated
            ? { cut: { index, bytes: message.content_bytes, truncated: true } }
            : {}),
        });
      if (message.tool_calls.length) {
        newest = message.tool_calls.map((call, position) =>
          add({ stored: call.id, index, position, call }),
        );
        hidden = message.tool_calls_total - newest.length;
      }
    } else if (role === "tool") {
      const stored = message.tool_call_id;
      const known = newest.find((saved) => saved.stored === stored && !saved.result);
      if (known) known.result = message;
      else {
        // The view shows four calls of a message; a result past them has only the call's id.
        add({ stored, index, position: 0, result: message });
        hidden -= 1;
      }
    }
  }
  const unmatched = matchApprovals([...calls.values()], approvals, asked, hidden <= 0);
  for (const approval of unmatched)
    if (approval.status === "pending") items.push({ kind: "approval", approval });
  return items;
}

const textPart = ({ text, cut }: { text: string; cut?: SavedText }): AidexPart => ({
  type: "text",
  text,
  state: "done",
  ...(cut ? { providerMetadata: { aidex: cut } } : {}),
});

function partOf(item: SavedItem): AidexPart {
  if (item.kind === "text") return textPart(item);
  return item.kind === "call" ? savedCallPart(item.saved) : approvalPart(item.approval);
}

function question(message: Message, id: string): AidexMessage {
  const { content, skills, attachments } = message;
  // A message sent with attachments only stores a fixed marker as its text.
  const text = attachments?.length && content === ATTACHMENT_ONLY_CONTENT ? "" : content;
  const cut = message.content_truncated
    ? { index: message.original_index, bytes: message.content_bytes, truncated: true }
    : undefined;
  return {
    id,
    role: "user",
    parts: text ? [textPart({ text, cut })] : [],
    metadata: {
      sent: { ...(skills?.length ? { skills } : {}), ...(attachments?.length ? { attachments } : {}) },
    },
  };
}

/**
 * The messages of a page that starts at a question. `idOf` gives a user message the id it had when
 * it was sent, so a list keeps its rows when the conversation is read again.
 */
export function toMessages(
  { messages, runs, approvals }: Pick<SessionDetail, "messages" | "runs" | "approvals">,
  idOf: (index: number) => string | undefined = () => undefined,
): AidexMessage[] {
  const roots = new Map<number, Run>();
  for (const run of runs)
    if (run.parent_run_id === null && run.message_index !== undefined)
      roots.set(run.message_index, run);

  const found: AidexMessage[] = [];
  const answer = (index: number, saved: readonly Message[]) => {
    const run = roots.get(index);
    const asked = approvals.filter(({ run_id }) => run_id === run?.id);
    const parts = savedItems(saved, asked).map(partOf);
    // A run that failed or stopped before it wrote anything still says so.
    if (!parts.length && (!run || run.status === "completed")) return;
    found.push({
      id: run?.id ?? `answer:${index}`,
      role: "assistant",
      parts,
      ...(run ? { metadata: { run } } : {}),
    });
  };

  const shown = messages.filter(({ role }) => role !== "system");
  for (let at = 0; at < shown.length; ) {
    const asked = shown[at];
    const index = asked.original_index;
    if (asked.role === "user") {
      found.push(question(asked, idOf(index) ?? `message:${index}`));
      at += 1;
    }
    const next = shown.findIndex(({ role }, place) => place >= at && role === "user");
    const end = next === -1 ? shown.length : next;
    answer(index, shown.slice(at, end));
    at = end;
  }
  return found;
}
