// Sending a message and running the answer. A run stays `running` until the test goes on with it
// through the chat script: nothing happens on its own.
import type { Run, SendParams, SessionDetail } from "../../dto/sessions";
import type { ConversationMethods } from "../../methods/conversation";
import { find, refuse, type Handlers } from "../handlers";
import { approval, bytesOf, call, run } from "./nativeView";
import {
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
import { whileUnlocked, type DesktopState } from "./state";

type ChatMethods = Pick<
  ConversationMethods,
  "message.send" | "agent.start" | "run.get" | "run.cancel" | "run.resume"
>;

/** Moves runs along. Each call throws when the run is in no state to do it. */
export type ChatScript = {
  /** Stream live output of a run, as the engine does: nothing is saved. */
  stream: (runId: string, text: string) => void;
  /**
   * Go on after an approval was answered: an approved call runs, and the run asks for its next
   * approval, or fails when that is what the call comes to. With no call left it keeps running.
   */
  proceed: (runId: string) => void;
  /** A running run makes this call next, and asks for approval. Returns the approval's id. */
  ask: (runId: string, request: ApprovalRequest) => string;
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
} {
  let started = 0;
  let asked = 0;
  /** The run each command started: sending one again answers with that run. */
  const commands = new Map<string, { request: string; run: Run }>();
  /** One root run at a time: `id` is the only one that may be active. */
  const requireOnlyRoot = ({ runs }: SessionDetail, id?: string) => {
    if (runs.some((run) => run.id !== id && run.parent_run_id === null && isActive(run)))
      refuse("conflict", "session already has an active root run");
  };

  const taskStarted = ({ session, run: { id } }: RunRecord) =>
    state.events.emit({ type: "task.started", data: { task_id: id } }, scopeOf(session));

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
    script: {
      stream(runId, text) {
        const { session, run: streaming } = only(isRunning, runId);
        const scope = scopeOf(session);
        if (streaming.parent_run_id === null)
          state.events.emit({ type: "agent.delta", data: { text } }, scope);
        state.events.emit({ type: "agent.run_delta", data: { agent_id: runId, text } }, scope);
      },
      proceed(runId) {
        const record = only(isRunning, runId);
        const [first] = state.pendingCalls.get(runId) ?? [];
        // A denied call was answered with the denial.
        if (first?.approval.status === "approved") {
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
      finish(runId, { status = "completed", reply, error } = {}) {
        const done = (run: Run) => isRunning(run) && run.pending_call_count === 0;
        const record = only(status === "completed" ? done : isActive, runId);
        if (reply !== undefined) append(record.session, "assistant", reply);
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
