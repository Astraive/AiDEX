// Sending a message and running the answer. A sent message starts a run that stays `running` until
// the test streams and finishes it with the chat script.
import type { Run, RunStatus, SendParams } from "../../dto/sessions";
import type { ConversationMethods } from "../../methods/conversation";
import { find, refuse, type Handlers } from "../handlers";
import { scopeOf } from "./conversation";
import { message, run } from "./conversationRecords";
import { whileUnlocked, type DesktopState } from "./state";

type ChatMethods = Pick<
  ConversationMethods,
  "message.send" | "agent.start" | "run.get" | "run.cancel" | "run.resume"
>;

export type ChatScript = {
  /** Stream live output of a run, as the engine does: nothing is saved. */
  stream: (runId: string, text: string) => void;
  /** End a run, saving `reply` as its last message. */
  finish: (runId: string, end?: { status?: RunStatus; reply?: string; error?: string }) => void;
};

const endEvent = {
  completed: "task.completed",
  cancelled: "task.cancelled",
  failed: "task.failed",
} as const;

export function createChat(state: DesktopState): {
  handlers: Handlers<ChatMethods>;
  script: ChatScript;
} {
  let started = 0;
  const locate = (runId: string) => {
    const isRun = ({ id }: Run) => id === runId;
    const session = find(state.conversations, ({ runs }) => runs.some(isRun), "run");
    return { session, run: find(session.runs, isRun, "run") };
  };
  const append = (session: ReturnType<typeof locate>["session"], role: "user" | "assistant", text: string) => {
    session.messages = [...session.messages, message(session.messages.length, role, text)];
    session.total_messages = session.messages.length;
  };

  const start = ({ session_id, content }: SendParams): Run => {
    const session = find(state.conversations, ({ id }) => id === session_id, "conversation");
    const next = run(`run_NEW${++started}`, session, "running", Date.now(), {
      message_index: session.messages.length,
    });
    append(session, "user", content);
    session.runs = [...session.runs, next];
    session.total_runs = session.runs.length;
    state.events.emit({ type: "task.started", data: { task_id: next.id } }, scopeOf(session));
    return next;
  };
  const finish: ChatScript["finish"] = (runId, { status = "completed", reply, error } = {}) => {
    const { session, run: ending } = locate(runId);
    if (reply !== undefined) append(session, "assistant", reply);
    Object.assign(ending, { status, error: error ?? null, updated_at: Date.now() });
    const type = endEvent[status as keyof typeof endEvent];
    if (type)
      state.events.emit(
        { type, data: { task_id: runId, ...(status === "failed" ? { reason: error ?? "" } : {}) } },
        scopeOf(session),
      );
  };

  return {
    script: {
      finish,
      stream(runId, text) {
        const { session, run: streaming } = locate(runId);
        const scope = scopeOf(session);
        if (streaming.parent_run_id === null)
          state.events.emit({ type: "agent.delta", data: { text } }, scope);
        state.events.emit({ type: "agent.run_delta", data: { agent_id: runId, text } }, scope);
      },
    },
    handlers: whileUnlocked<Handlers<ChatMethods>>(state, {
      "message.send": start,
      "agent.start": start,
      "run.get": ({ id }) => locate(id).run,
      "run.cancel": ({ id }) => {
        finish(id, { status: "cancelled" });
        return locate(id).run;
      },
      "run.resume": () => refuse("conflict", "this run cannot be resumed"),
    }),
  };
}
