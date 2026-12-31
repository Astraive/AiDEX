// Sending a message and running the answer. A run stays `running` until the test goes on with it
// through the chat script: nothing happens on its own.
import type { Question } from "../../dto/events";
import type { Run, SendParams, SessionDetail, ToolCall } from "../../dto/sessions";
import type { ConversationMethods } from "../../methods/conversation";
import { find, refuse, type Handlers } from "../handlers";
import { waitForUser } from "./meta";
import { approval, bytesOf, call, message, run, wholeText } from "./nativeView";
import {
  announce,
  answerCall,
  append,
  dropCalls,
  endRun,
  isActive,
  locateRun,
  requestApproval,
  scopeOf,
  type EndStatus,
  type RunRecord,
} from "./runs";
import {
  requireNoStop,
  whileUnlocked,
  type DesktopState,
  type FreeCall,
  type PendingCall,
} from "./state";

type ChatMethods = Pick<
  ConversationMethods,
  "message.send" | "agent.start" | "run.get" | "run.cancel" | "run.resume"
>;

/** Moves runs along. Each call throws when the run is in no state to do it. */
export type ChatScript = {
  /** Stream live output of a run, as the engine does: nothing is saved. */
  stream: (runId: string, text: string) => void;
  /** Save `text` as what the run is writing, in place of what was saved of it before. */
  save: (runId: string, text: string) => void;
  /**
   * End what the run writes with `calls`, saving both. The run handles them in order: it asks for
   * the approval of the first, or waits for `begin`.
   */
  callTools: (runId: string, calls: (PendingCall | FreeCall)[], text?: string) => void;
  /**
   * Report that the first call left was requested and started. `named`: by its saved id, too, which
   * an older daemon leaves out. Returns the id its events use.
   */
  begin: (runId: string, options?: { named?: boolean }) => string;
  /** Report the end of the call that began, then save its result, in the daemon's order. */
  answer: (runId: string, result: string, how?: "completed" | "failed" | "denied") => void;
  /**
   * Go on after an approval was answered: an approved call runs, and the run asks for its next
   * approval, or fails when that is what the call comes to. With no call left it keeps running.
   */
  proceed: (runId: string) => void;
  /** A running run makes this call next, and asks for approval. Returns the approval's id. */
  ask: (runId: string, request: ApprovalRequest) => string;
  /**
   * An external runtime asks the user something in a running run: a `text` to answer by typing, or
   * whole questions. The run stays `running`, and no saved record holds the question. Returns the
   * id `runtime.session.answer` takes.
   */
  question: (runId: string, asks: string | Question[]) => string;
  /** End a run, saving `reply` as its last message. Only one with no call left can complete. */
  finish: (runId: string, end?: { status?: EndStatus; reply?: string; error?: string }) => void;
};

/** A call that needs approval, with its whole arguments and preview. */
export type ApprovalRequest = { tool_name: string; arguments: unknown; preview: unknown };

const EXPIRED_CALL =
  "Tool interrupted or approval expired; no automatic retry. Ask for a fresh call if still needed.";

export function createChat(state: DesktopState): {
  handlers: Handlers<ChatMethods>;
  script: ChatScript;
  /** Start a run with a message, as `message.send` does. */
  send: (params: SendParams) => Run;
} {
  let started = 0;
  let asked = 0;
  let questioned = 0;
  let requested = 0;
  /** The call each run is on, as its events name it. */
  const begun = new Map<string, { call_id: string; stored_call_id?: string }>();
  /** The run each command started: sending one again answers with that run. */
  const commands = new Map<string, { request: string; run: Run }>();
  /** One root run at a time: `id` is the only one that may be active. */
  const requireOnlyRoot = ({ runs }: SessionDetail, id?: string) => {
    if (runs.some((run) => run.id !== id && run.parent_run_id === null && isActive(run)))
      refuse("conflict", "session already has an active root run");
  };

  const taskStarted = ({ session, run: { id } }: RunRecord) =>
    state.events.emit({ type: "task.started", data: { task_id: id } }, scopeOf(session));

  /** Save what a run writes. It has one message for it until that has calls. */
  const write = (session: SessionDetail, text?: string, calls: ToolCall[] = []) => {
    const last = session.messages.at(-1);
    const isOpen = last?.role === "assistant" && !last.tool_calls_total;
    if (isOpen) session.messages = session.messages.slice(0, -1);
    const content = text ?? (isOpen ? wholeText(last) : "");
    const written = message(session.messages.length, "assistant", content, { calls });
    session.messages = [...session.messages, written];
    session.total_messages = session.messages.length;
  };

  const isRunning = ({ status }: Run) => status === "running";
  /** The run, for a script call. A test that asks for what no run does gets an error of its own. */
  const only = (can: (run: Run) => boolean, runId: string) => {
    const record = locateRun(state, runId);
    const { status, pending_call_count } = record.run;
    if (!can(record.run))
      throw new Error(`${runId} is ${status} with ${pending_call_count} calls left`);
    return record;
  };

  const start = ({
    session_id,
    command_id,
    content,
    attachments = [],
    ...options
  }: SendParams): Run => {
    const session = find(state.conversations, ({ id }) => id === session_id, "conversation");
    if (!(content.trim() || attachments.length) || !command_id || bytesOf(command_id) > 128)
      refuse("conflict", "invalid message or command id");
    const command = `${session_id} ${command_id}`;
    const { parent_run_id, skills, web_search } = options;
    const request = JSON.stringify([content, attachments, parent_run_id, skills, web_search]);
    const sent = commands.get(command);
    if (sent)
      return sent.request === request
        ? sent.run
        : refuse("conflict", "command id reused with different arguments");
    requireNoStop(state);
    requireOnlyRoot(session);

    const next = run(`run_NEW${++started}`, session, "running", Date.now(), {
      message_index: session.messages.length,
    });
    commands.set(command, { request, run: next });
    append(session, "user", content);
    session.runs = [...session.runs, next];
    session.total_runs = session.runs.length;
    taskStarted({ session, run: next });
    return next;
  };

  return {
    send: start,
    script: {
      stream(runId, text) {
        const { session, run: streaming } = only(isRunning, runId);
        const scope = scopeOf(session);
        if (streaming.parent_run_id === null)
          state.events.emit({ type: "agent.delta", data: { text } }, scope);
        state.events.emit({ type: "agent.run_delta", data: { agent_id: runId, text } }, scope);
      },
      save(runId, text) {
        write(only(isRunning, runId).session, text);
      },
      callTools(runId, calls, text) {
        const record = only(isRunning, runId);
        write(record.session, text, calls.map(({ call }) => call));
        state.pendingCalls.set(runId, calls);
        record.run.pending_call_count = calls.length;
        requestApproval(state, record);
      },
      begin(runId, { named = false } = {}) {
        const { session } = only(isRunning, runId);
        const [first] = state.pendingCalls.get(runId) ?? [];
        if (!first) throw new Error(`${runId} has no call left`);
        const { id, name } = first.call;
        const call_id = `call_EVENT${++requested}`;
        const data = { call_id, ...(named ? { stored_call_id: id } : {}) };
        begun.set(runId, data);
        const tool_id = name.startsWith("mcp__") ? "mcp.call" : name.replace("_", ".");
        const scope = scopeOf(session);
        state.events.emit(
          { type: "tool.requested", data: { ...data, tool_id, summary: name, risk: "low" } },
          scope,
        );
        state.events.emit({ type: "tool.started", data }, scope);
        return call_id;
      },
      answer(runId, result, how = "completed") {
        const record = only(isRunning, runId);
        const call = begun.get(runId);
        if (!call) throw new Error(`${runId} has begun no call`);
        begun.delete(runId);
        const details = {
          completed: { duration_ms: 120, summary: "native tool completed" },
          failed: { code: "tool_failed", message: "native tool failed" },
          denied: { reason: "denied by the user" },
        };
        state.events.emit(
          { type: `tool.${how}`, data: { ...call, ...details[how] } },
          scopeOf(record.session),
        );
        answerCall(state, record, result);
      },
      proceed(runId) {
        const record = only(isRunning, runId);
        const [first] = state.pendingCalls.get(runId) ?? [];
        // A denied call was answered with the denial.
        if (first?.approval !== undefined && first.approval.status === "approved") {
          if ("error" in first.outcome) return endRun(state, record, "failed", first.outcome.error);
          answerCall(state, record, first.outcome.result);
        }
        taskStarted(record);
        requestApproval(state, record);
      },
      ask(runId, { tool_name, arguments: args, preview }) {
        const record = only(isRunning, runId);
        const id = `approval_ASKED${++asked}`;
        const next = {
          call: call(id, tool_name, args),
          approval: approval(id, runId, tool_name, args, preview),
          outcome: { result: "done" },
        };
        const calls = [next, ...(state.pendingCalls.get(runId) ?? [])];
        state.pendingCalls.set(runId, calls);
        record.run.pending_call_count = calls.length;
        requestApproval(state, record);
        return id;
      },
      question(runId, asks) {
        const { session } = only(isRunning, runId);
        waitForUser(session);
        announce(state, session);
        const questions =
          typeof asks === "string"
            ? [{ id: "question_1", text: asks, options: [], multiple: false }]
            : asks;
        const request_id = `question_${runId}_${++questioned}`;
        const open = state.questions.get(runId) ?? [];
        state.questions.set(runId, [...open, { request_id, questions }]);
        const data = { agent_id: runId, request_id, status: "asked", questions };
        state.events.emit({ type: "agent.question", data }, scopeOf(session));
        return request_id;
      },
      finish(runId, { status = "completed", reply, error } = {}) {
        const done = (run: Run) => isRunning(run) && run.pending_call_count === 0;
        const record = only(status === "completed" ? done : isActive, runId);
        if (reply !== undefined) write(record.session, reply);
        endRun(state, record, status, error);
      },
    },
    handlers: whileUnlocked<Handlers<ChatMethods>>(state, {
      "message.send": start,
      "agent.start": start,
      "run.get": ({ id }) => locateRun(state, id).run,
      "run.cancel": ({ id }) => {
        const record = locateRun(state, id);
        endRun(state, record, "cancelled");
        return record.run;
      },
      "run.resume": ({ id }) => {
        const record = locateRun(state, id);
        requireNoStop(state);
        const { session, run: resumed } = record;
        if (resumed.status !== "interrupted" && resumed.status !== "waiting_approval")
          refuse("conflict", "only an interrupted run can resume");
        requireOnlyRoot(session, id);
        dropCalls(state, record, EXPIRED_CALL);
        Object.assign(resumed, { status: "running", error: null });
        taskStarted(record);
        return { ...resumed, status: "pending" };
      },
    }),
  };
}
