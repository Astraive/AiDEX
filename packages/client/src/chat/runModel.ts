// What a run has written so far: what is saved of it, with what its events added on top. The saved
// conversation is right about everything it holds; events bring text early, and what is never saved.
import type { EventEnvelope } from "../dto/daemon";
import { EPHEMERAL_EVENTS, type KnownEvent, type Subagent } from "../dto/events";
import type { RuntimeSession } from "../dto/runtimeSession";
import type { Approval, Message, Run, RunStatus, SessionDetail } from "../dto/sessions";
import { isFor, savedItems, type Asked, type SavedItem } from "./history";
import { LiveText, type Place } from "./liveText";
import type {
  AidexMetadata,
  AidexPart,
  LiveRun,
  ProcessOutput,
  RunNotice,
  RunUsage,
} from "./messages";
import {
  approvalPart,
  canBeAbout,
  followedCallPart,
  hasEnded,
  isLeftOut,
  savedCallPart,
  toolOf,
  type FollowedCall,
  type SavedCall,
} from "./toolParts";

export type RunEnd = Extract<RunStatus, "completed" | "failed" | "cancelled" | "interrupted">;
export const isActive = ({ status }: Run): boolean =>
  status === "pending" || status === "running" || status === "waiting_approval";
export const isRoot = ({ parent_run_id }: Run): boolean => parent_run_id === null;
/** The run that works on a conversation, by what was read. */
export const activeOf = ({ runs }: Pick<SessionDetail, "runs">): Run | undefined =>
  runs.findLast((run) => isRoot(run) && isActive(run));

/**
 * What an event asks of the follower: to read the conversation, and then to end the answer.
 * `starts`: the run works, so an interruption that was told of before is over.
 */
export type Effect = { read?: true; end?: RunEnd; starts?: true };

/** Something only events tell, at the place it came: after some text and some saved calls. */
type Mark = { place: Place; calls: number; tools: number } & (
  | { kind: "reasoning"; text: string }
  | { kind: "call"; id: string }
  | { kind: "approval"; id: string }
  | { kind: "notice"; id: string; notice: RunNotice }
  | { kind: "process"; output: ProcessOutput }
);
type MarkContent = Mark extends infer M ? (M extends Mark ? Omit<M, keyof Position> : never) : never;
type Position = { place: Place; calls: number; tools: number };

/** One part, or a stretch of the text that becomes one. */
type Entry = { text: { start: number; end: number } } | PartEntry;
/** `message`: the saved message that made the call. `aside`: it does not end the text it comes in. */
type PartEntry = { part: AidexPart; message?: number; aside?: boolean };

/**
 * The AI SDK merges metadata into what a message has, so a value that is only left out would keep
 * the one it had before.
 */
const NOT_REPORTED: RunUsage = {
  input_tokens: null,
  output_tokens: null,
  cache_read_tokens: null,
  cache_write_tokens: null,
  cost_micro_usd: null,
  context_tokens: null,
  context_window: null,
};
/** Most text kept of one process, from its end. */
const OUTPUT_LIMIT = 64 * 1024;

const encoder = new TextEncoder();
const decoder = new TextDecoder();

export class RunModel {
  #run: Run;
  #messages: Message[] = [];
  #items: SavedItem[] = [];
  /** The calls in `#items`, and those with one saved id, in order. */
  #calls: SavedCall[] = [];
  #sameId = new Map<string | null, SavedCall[]>();
  readonly #approvals = new Map<string, Approval>();
  /** What is known of the saved call each request was made for. */
  readonly #asked = new Map<string, Asked>();
  /** The event id of the call each request was made for, when both name the same saved id. */
  readonly #askedFor = new Map<string, string>();
  #text: LiveText;
  #end?: RunEnd;
  /** Another program runs the tools: the conversation holds no record of its calls. */
  #external?: boolean;

  readonly #marks: Mark[] = [];
  #live: LiveRun = {};
  /** By the id events use, in the order they came. */
  readonly #followed = new Map<string, FollowedCall>();
  /** The `SavedCall.id` of the call each event id is for. */
  readonly #savedIds = new Map<string, string>();
  /** Tool events so far: reasoning on either side of one is not one thought. */
  #tools = 0;
  /** The parts of calls, which change only with an event or a read: text alone costs little. */
  readonly #parts = new Map<string, AidexPart>();
  /** Every tool event so far was heard, and all were about calls of this run. */
  #hearsAll: boolean;

  /** `isNew`: the run was only just started, so all of its events are going to arrive here. */
  constructor(run: Run, isNew: boolean) {
    this.#run = run;
    this.#hearsAll = isNew;
    this.#text = new LiveText(isNew);
  }

  get run(): Run {
    return this.#end ? { ...this.#run, status: this.#end } : this.#run;
  }

  /** The first message the next read needs: every one before it stays as it is. */
  get from(): number {
    const answer = this.#messages.findLast(({ role }) => role === "assistant");
    return answer?.original_index ?? (this.#run.message_index ?? -1) + 1;
  }

  /** The stream dropped: output may be missing. */
  interrupt(): void {
    this.#hearsAll = false;
    this.#text.interrupt();
  }

  end(status: RunEnd): void {
    this.#end = status;
    this.#text.end(status === "completed");
    if (this.#live.questions) this.#live = { ...this.#live, questions: [] };
    if (this.#live.queue) this.#live = { ...this.#live, queue: { steering: [], queued: [] } };
  }

  /** The whole text of a message whose view is cut, when it was read before or is in the live output. */
  textOf(message: Message, before: readonly Message[]): string | undefined {
    const read = this.#messages.find((one) => one.original_index === message.original_index);
    if (read?.content_bytes === message.content_bytes && read.content.startsWith(message.content))
      return read.content;
    const position = before
      .filter(({ role }) => role === "assistant")
      .reduce((length, { content }) => length + content.length, 0);
    const live = this.#text.since(position);
    const bytes = encoder.encode(live ?? "");
    if (bytes.length < message.content_bytes) return undefined;
    const text = decoder.decode(bytes.subarray(0, message.content_bytes));
    return text.startsWith(message.content) ? text : undefined;
  }

  /** The messages of the run in `session`, after those this model keeps. */
  merge({ messages, messages_offset }: Pick<SessionDetail, "messages" | "messages_offset">) {
    const after = this.#run.message_index ?? -1;
    const read = messages.filter(({ original_index }) => original_index > after);
    const next = read.findIndex(({ role }) => role === "user");
    return {
      kept: this.#messages.filter(({ original_index }) => original_index < messages_offset),
      read: next === -1 ? read : read.slice(0, next),
    };
  }

  /**
   * Take what was read. `messages` are all of the run's, with their whole text. `waiting` are the
   * events that came before the read was done and were not applied yet.
   */
  save(
    session: Pick<SessionDetail, "runs" | "approvals" | "runtime_id">,
    messages: Message[],
    waiting: readonly EventEnvelope[] = [],
  ) {
    this.#run = { ...this.#run, ...session.runs.find(({ id }) => id === this.#run.id) };
    this.#external = Boolean(session.runtime_id);
    // Tool events do not say which run they are from.
    if (session.runs.some(({ parent_run_id }) => parent_run_id === this.#run.id))
      this.#hearsAll = false;
    this.#messages = messages;
    this.#parts.clear();
    const approvals = session.approvals.filter(({ run_id }) => run_id === this.#run.id);
    for (const approval of approvals) this.#approvals.set(approval.id, approval);
    this.#items = savedItems(messages, approvals, this.#asked);
    this.#calls = this.#items.flatMap((item) => (item.kind === "call" ? [item.saved] : []));
    this.#sameId = new Map();
    for (const saved of this.#calls) {
      const { id, stored, approval } = saved;
      const same = this.#sameId.get(stored);
      if (same) same.push(saved);
      else this.#sameId.set(stored, [saved]);
      // While it is open there is no doubt which call it is for.
      if (approval?.status === "pending") this.#know(approval.id, { call: id });
    }

    this.#pair();
    const written = messages
      .filter(({ role }) => role === "assistant")
      .map(({ content }) => content)
      .join("");
    const isResting =
      this.#run.status === "waiting_approval" || this.#calls.some(({ result }) => !result);
    const hasOutput = waiting.some(
      ({ event }) => event.type === "agent.run_delta" && event.data?.agent_id === this.#run.id,
    );
    this.#text.save(written, isResting && !hasOutput);
    for (const item of this.#items) {
      if (item.kind !== "approval") continue;
      const { id } = item.approval;
      this.#know(id, { after: messages.at(-1)?.original_index });
      if (!this.#hasMark("approval", id)) this.#mark({ kind: "approval", id });
    }
  }

  /**
   * Take what the runtime says now about the questions and messages that wait in the run. No saved
   * record holds them, so this is how a chat learns of those whose events it missed.
   */
  open({ run, questions, steering, queued }: RuntimeSession): void {
    if (run?.id !== this.#run.id) return;
    this.#live = {
      ...this.#live,
      queue: { steering, queued },
      questions: questions.map((asked) => ({ ...asked, status: "asked" })),
    };
  }

  /** Something that was announced is not saved yet: another read is going to have it. */
  get isBehind(): boolean {
    if (this.#text.isWaiting) return true;
    return [...this.#followed].some(([id, { state }]) => {
      const saved = this.#savedCall(id);
      return hasEnded(state) && saved !== undefined && !saved.result;
    });
  }

  /** The saved call an event is about, once it was read. */
  #savedCall(id: string): SavedCall | undefined {
    const saved = this.#savedIds.get(id);
    return saved === undefined ? undefined : this.#calls.find((call) => call.id === saved);
  }

  /**
   * Finds the saved call of each event id. Calls of several messages can be saved with one id, and
   * a daemon may not send `stored_call_id` at all, so events with the same name are told apart by
   * order. That is certain while all events of the run came and those of no other. Otherwise only
   * the call that is open can be told, and nothing is said of the ones that are done.
   */
  #pair(): void {
    const names = new Map<string | undefined, string[]>();
    for (const [event, { stored }] of this.#followed) {
      const events = names.get(stored);
      if (events) events.push(event);
      else names.set(stored, [event]);
    }
    for (const [stored, events] of names) {
      const calls = this.#callsNamed(stored);
      const isOne = calls.length === 1 && events.length === 1;
      const inOrder = this.#hearsAll ? calls.filter(({ result }) => !isLeftOut(result)) : [];
      for (const event of events) {
        const followed = this.#followed.get(event) as FollowedCall;
        const isIts = ({ call }: SavedCall) => isTool(followed.tool_id, call?.name);
        if (this.#hearsAll && hasEnded(followed.state)) {
          // Some calls are answered without an event. Their tools have another name.
          const at = inOrder.findIndex(isIts);
          const [its] = at === -1 ? [] : inOrder.splice(0, at + 1).slice(-1);
          this.#setPair(event, its?.id);
          continue;
        }
        // One that did not end was given up when others came after it.
        const isLast = event === events.at(-1);
        const open = this.#hearsAll ? inOrder.find(isIts) : calls.find(({ result }) => !result);
        const its = isOne ? calls[0] : isLast ? open : undefined;
        const isSo = its && isIts(its) && (this.#hearsAll || canBeAbout(followed, its));
        this.#setPair(event, isSo ? its.id : undefined);
      }
    }
  }

  /** The calls that events with this `stored_call_id` can be about. */
  #callsNamed(stored: string | undefined): readonly SavedCall[] {
    return stored === undefined ? this.#calls : (this.#sameId.get(stored) ?? []);
  }

  /** Whether an event is about the call found for it. A late one can be about one before that. */
  #isTold({ stored }: FollowedCall): boolean {
    return this.#hearsAll || this.#callsNamed(stored).length === 1;
  }

  #setPair(event: string, id: string | undefined): void {
    const before = this.#savedIds.get(event);
    if (id === before) return;
    for (const one of [before, id]) if (one !== undefined) this.#parts.delete(one);
    if (id === undefined) this.#savedIds.delete(event);
    else this.#savedIds.set(event, id);
  }

  apply(envelope: EventEnvelope): Effect {
    if (!EPHEMERAL_EVENTS.has(envelope.event.type)) this.#text.settle();
    // An event of a type that is not in the list falls through to the end.
    const event = { data: {}, ...envelope.event } as KnownEvent;
    const isOurs = (id: string) => id === this.#run.id;
    switch (event.type) {
      case "agent.run_delta":
        if (isOurs(event.data.agent_id)) this.#text.append(event.data.text);
        return {};
      case "agent.thinking_delta":
        if (isOurs(event.data.agent_id)) this.#think(event.data.text);
        return {};
      case "agent.usage":
        if (isOurs(event.data.agent_id))
          this.#live = { ...this.#live, usage: { ...NOT_REPORTED, ...event.data.usage } };
        return {};
      case "agent.todos":
        if (isOurs(event.data.agent_id)) this.#live = { ...this.#live, todos: event.data.phases };
        return {};
      case "agent.queue": {
        const { agent_id, steering, queued } = event.data;
        if (isOurs(agent_id)) this.#live = { ...this.#live, queue: { steering, queued } };
        return {};
      }
      case "agent.subagent": {
        const { agent_id, ...subagent } = event.data;
        if (isOurs(agent_id)) this.#setSubagent(subagent);
        return {};
      }
      case "agent.question": {
        const { agent_id, ...request } = event.data;
        if (!isOurs(agent_id)) return {};
        const others = (this.#live.questions ?? []).filter(
          ({ request_id }) => request_id !== request.request_id,
        );
        const questions = request.status === "asked" ? [...others, request] : others;
        this.#live = { ...this.#live, questions };
        return {};
      }
      case "agent.notice": {
        const { agent_id, level, message, source = null } = event.data;
        if (isOurs(agent_id)) this.#notice({ kind: "notice", level, message, source });
        return {};
      }
      case "model.fallback": {
        const { from, to, reason } = event.data;
        this.#notice({ kind: "fallback", from, to, reason });
        return {};
      }
      case "agent.retry": {
        const { attempt, reason } = event.data;
        this.#notice({ kind: "retry", attempt, reason });
        return {};
      }
      case "process.output":
        this.#print(event.data.process_id, event.data.chunk);
        return {};
      case "tool.requested": {
        const { call_id, stored_call_id, tool_id } = event.data;
        return this.#follow(call_id, stored_call_id, { state: "requested", tool_id });
      }
      case "tool.started":
        return this.#follow(event.data.call_id, event.data.stored_call_id, { state: "running" });
      case "tool.completed": {
        const { call_id, stored_call_id, duration_ms } = event.data;
        return this.#follow(call_id, stored_call_id, { state: "completed", duration_ms });
      }
      case "tool.failed": {
        const { call_id, stored_call_id, message } = event.data;
        return this.#follow(call_id, stored_call_id, { state: "failed", message });
      }
      case "tool.denied": {
        const { call_id, stored_call_id, reason } = event.data;
        return this.#follow(call_id, stored_call_id, { state: "denied", message: reason });
      }
      case "tool.detail": {
        const { call_id, stored_call_id, part, text, truncated } = event.data;
        return this.#follow(call_id, stored_call_id, { [part]: { text, truncated } });
      }
      case "task.started":
        if (!isOurs(event.data.task_id)) return { read: true };
        return this.#run.status === "running" ? { starts: true } : { starts: true, read: true };
      case "task.completed":
        return isOurs(event.data.task_id) ? { read: true, end: "completed" } : { read: true };
      case "task.failed":
        return isOurs(event.data.task_id) ? { read: true, end: "failed" } : { read: true };
      case "task.cancelled":
        return isOurs(event.data.task_id) ? { read: true, end: "cancelled" } : { read: true };
      case "run.interrupted":
        return isOurs(event.data.run_id) ? { read: true, end: "interrupted" } : { read: true };
      case "approval.created":
      case "approval.approved":
      case "approval.denied":
      case "approval.revoked":
      case "approval.expired":
      case "approval.cancelled": {
        const { approval_id, stored_call_id } = event.data;
        if (this.#approvals.get(approval_id)?.status === "pending") this.#text.goOn();
        if (stored_call_id !== undefined)
          this.#name(approval_id, stored_call_id, event.type === "approval.created");
        // It moves to that call from wherever it was shown.
        this.#parts.clear();
        return { read: true };
      }
      default:
        return {};
    }
  }

  #hasMark(kind: "approval" | "call", id: string): boolean {
    return this.#marks.some((mark) => mark.kind === kind && mark.id === id);
  }

  #mark(content: MarkContent): void {
    const position = { place: this.#text.here(), calls: this.#calls.length, tools: this.#tools };
    this.#marks.push({ ...position, ...content } as Mark);
  }

  #think(text: string): void {
    const last = this.#marks.at(-1);
    const goesOn =
      last?.kind === "reasoning" && last.tools === this.#tools && this.#text.isHere(last.place);
    if (goesOn) last.text += text;
    else this.#mark({ kind: "reasoning", text });
  }

  #notice(notice: RunNotice): void {
    this.#mark({ kind: "notice", id: `notice-${this.#marks.length + 1}`, notice });
  }

  #setSubagent(subagent: Subagent): void {
    const subagents = [...(this.#live.subagents ?? [])];
    const at = subagents.findIndex(({ subagent_id }) => subagent_id === subagent.subagent_id);
    subagents.splice(at === -1 ? subagents.length : at, 1, subagent);
    this.#live = { ...this.#live, subagents };
  }

  /** Processes are not told apart by run, so one counts only while a call of this run is open. */
  #print(process_id: string, chunk: string): void {
    const known = this.#marks.find(
      (mark) => mark.kind === "process" && mark.output.process_id === process_id,
    );
    if (known?.kind === "process") {
      const text = known.output.text + chunk;
      const kept = text.slice(-OUTPUT_LIMIT);
      known.output = { ...known.output, text: kept, truncated: known.output.truncated || kept !== text };
      return;
    }
    const call = this.#runningCall();
    if (call !== undefined)
      this.#mark({ kind: "process", output: { process_id, text: chunk, truncated: false, call } });
  }

  /** The call that runs now, by the id of its events or, when none was heard of, the one it is saved with. */
  #runningCall(): string | undefined {
    const [event] = [...this.#followed].findLast(([, { state }]) => state === "running") ?? [];
    // A run makes its calls in order, so of the saved ones it is the first without a result.
    return event ?? this.#calls.find(({ result }) => !result)?.id;
  }

  #know(approval: string, about: Asked): void {
    this.#asked.set(approval, { ...this.#asked.get(approval), ...about });
  }

  /** An event named the call of a request. `isNew`: the request was made just now. */
  #name(approval: string, stored: string, isNew: boolean): void {
    this.#know(approval, { named: stored });
    if (this.#askedFor.has(approval)) return;
    const last = [...this.#followed].findLast(([, followed]) => followed.stored === stored);
    // A call that is over asks for nothing: the request is for the next one with that id.
    if (last && !(isNew && hasEnded(last[1].state))) this.#askedFor.set(approval, last[0]);
  }

  /** An open request that named its call before anything was heard of that is for this one. */
  #join(event: string, stored: string): void {
    for (const [approval, { named }] of this.#asked) {
      const { status } = this.#approvals.get(approval) ?? { status: "pending" };
      if (named === stored && status === "pending" && !this.#askedFor.has(approval))
        this.#askedFor.set(approval, event);
    }
  }

  /** Remember what an event says about a call. What it came to is saved, so an end needs a read. */
  #follow(id: string, stored: string | undefined, said: Partial<FollowedCall>): Effect {
    const known = this.#followed.get(id);
    const isRepeated =
      !known &&
      stored !== undefined &&
      [...this.#followed.values()].some((other) => other.stored === stored);
    if (!known) {
      this.#tools += 1;
      this.#mark({ kind: "call", id });
      if (stored !== undefined) this.#join(id, stored);
    }
    // Events can come late: a call that runs is not requested again, and one that ended stays so.
    const isOld =
      known &&
      said.state !== undefined &&
      (said.state === "requested" || (hasEnded(known.state) && !hasEnded(said.state)));
    const next: FollowedCall = {
      ...(known ?? { state: "requested" }),
      ...(stored === undefined ? {} : { stored }),
      ...said,
    };
    this.#followed.set(id, isOld ? { ...next, state: known.state } : next);
    this.#pair();
    // Its part is kept under its saved id, or under this one when the call is not saved.
    this.#parts.delete(id);
    this.#parts.delete(this.#savedIds.get(id) ?? id);
    const call = this.#savedCall(id);
    if (stored !== undefined && call && !call.result && this.#isTold(next)) this.#text.goOn();
    if (this.#external) return {};
    // What was read last can end before a call whose id was heard of already.
    const hasNews = !call || isRepeated || (said.state !== undefined && hasEnded(said.state));
    return hasNews ? { read: true } : {};
  }

  get metadata(): AidexMetadata {
    const hasLive = Object.keys(this.#live).length > 0;
    return { run: this.run, ...(hasLive ? { live: this.#live } : {}) };
  }

  /** Everything the answer shows, in order. */
  get parts(): AidexPart[] {
    const { whole } = this.#text;
    const entries = this.#savedEntries(whole.length);
    let from = 0;
    for (const mark of this.#marks) {
      const entry = this.#entryOf(mark);
      if (!entry) continue;
      const at = Math.max(from, placeIn(entries, mark, this.#text.positionOf(mark.place), !entry.aside));
      entries.splice(at, 0, entry);
      from = at + 1;
    }
    const isDone = (at: number) =>
      this.#end !== undefined || entries.slice(at + 1).some((entry) => !("aside" in entry));
    return entries.map((entry, at): AidexPart => {
      if ("text" in entry)
        return {
          type: "text",
          text: whole.slice(entry.text.start, entry.text.end),
          state: isDone(at) ? "done" : "streaming",
        };
      const { part } = entry;
      return part.type === "reasoning"
        ? { ...part, state: isDone(at) ? "done" : "streaming" }
        : part;
    });
  }

  #savedEntries(length: number): Entry[] {
    const entries: Entry[] = [];
    let end = 0;
    for (const item of this.#items) {
      if (item.kind === "approval") continue;
      if (item.kind === "call") {
        const { saved } = item;
        const part = this.#partOf(saved.id, (followed) => {
          const isLate =
            followed && hasEnded(followed.state) && !saved.result && !this.#isTold(followed);
          return savedCallPart(saved, isLate ? undefined : followed);
        });
        entries.push({ part, message: item.saved.index });
        continue;
      }
      entries.push({ text: { start: end, end: end + item.text.length } });
      end += item.text.length;
    }
    if (length <= end) return entries;
    const last = entries.at(-1);
    if (last && "text" in last) last.text.end = length;
    else entries.push({ text: { start: end, end: length } });
    return entries;
  }

  #partOf(id: string, make: (followed?: FollowedCall) => AidexPart): AidexPart {
    let part = this.#parts.get(id);
    if (!part) {
      const event = [...this.#savedIds].find(([, saved]) => saved === id)?.[0] ?? id;
      part = make(this.#followed.get(event));
      this.#parts.set(id, part);
    }
    return part;
  }

  /** Whether a call is only known from its events, as those of another program are. */
  #isUnsaved(event: string): boolean {
    return this.#external === true && this.#followed.has(event) && !this.#savedCall(event);
  }

  /** The newest request made for a call, by the id the events of the call use. */
  #requestFor(event: string): Approval | undefined {
    return [...this.#approvals.values()].findLast((approval) => this.#isAbout(approval, event));
  }

  /** Whether a request names this call, and does not ask for something else than the call does. */
  #isAbout(approval: Approval, event: string): boolean {
    const followed = this.#followed.get(event);
    if (!followed || this.#askedFor.get(approval.id) !== event) return false;
    if (!isTool(toolOf(followed), approval.tool_name)) return false;
    const { text, truncated } = followed.arguments ?? { text: "", truncated: true };
    const does = { name: approval.tool_name, arguments: text, arguments_truncated: truncated };
    return isFor(approval, does) !== false;
  }

  /** Whether a request is shown with the call it was made for. */
  #isOnCall(approval: Approval): boolean {
    if (this.#calls.some((saved) => saved.approval?.id === approval.id)) return true;
    const event = this.#askedFor.get(approval.id);
    return event !== undefined && this.#isUnsaved(event) && this.#isAbout(approval, event);
  }

  #entryOf(mark: Mark): PartEntry | undefined {
    switch (mark.kind) {
      case "reasoning":
        return { part: { type: "reasoning", text: mark.text } };
      case "call": {
        // A call that is saved is shown in its place there.
        const followed = this.#followed.get(mark.id);
        if (!followed || !this.#isUnsaved(mark.id)) return undefined;
        const make = () => followedCallPart(mark.id, followed, this.#requestFor(mark.id));
        return { part: this.#partOf(mark.id, make) };
      }
      case "approval": {
        const approval = this.#approvals.get(mark.id);
        if (!approval || this.#isOnCall(approval)) return undefined;
        return { part: approvalPart(approval) };
      }
      case "notice":
        return { part: { type: "data-notice", id: mark.id, data: mark.notice }, aside: true };
      case "process": {
        const { output } = mark;
        // The call can be saved, and get that id, after it began to print.
        const data = { ...output, call: this.#savedIds.get(output.call) ?? output.call };
        return { part: { type: "data-process", id: output.process_id, data }, aside: true };
      }
    }
  }
}

/** Whether `name` can be the tool an event names `tool_id` (`fs.write`: `fs_write`). */
function isTool(tool_id: string | undefined, name: string | undefined): boolean {
  if (tool_id === undefined || name === undefined || tool_id === name) return true;
  return tool_id === "mcp.call" ? name.startsWith("mcp__") : tool_id.replaceAll(".", "_") === name;
}

/**
 * Where a mark goes: after the text written before it and after the saved calls it followed, with
 * the other calls of their message. `splits`: a text it came in the middle of ends there.
 */
function placeIn(entries: Entry[], mark: Mark, position: number, splits: boolean): number {
  let at = 0;
  let calls = mark.calls;
  let message: number | undefined;
  entries.forEach((entry, index) => {
    if (!("message" in entry)) return;
    if (calls > 0) {
      calls -= 1;
      message = entry.message;
    } else if (entry.message !== message) return;
    at = index + 1;
  });
  for (let index = 0; index < entries.length; index += 1) {
    const entry = entries[index];
    if (!("text" in entry)) continue;
    const { start, end } = entry.text;
    if (start >= position) break;
    if (splits && position < end)
      entries.splice(index, 1, { text: { start, end: position } }, { text: { start: position, end } });
    at = Math.max(at, index + 1);
  }
  return at;
}
