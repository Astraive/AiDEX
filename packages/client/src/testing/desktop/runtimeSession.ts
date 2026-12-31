// The open session of a conversation on OMP, the only runtime that keeps one. OMP asks no questions
// yet, so one is only open once a test asked it with `chat.question`.
import type {
  OpenQuestions,
  RuntimeMessage,
  RuntimeReply,
  RuntimeSession,
} from "../../dto/runtimeSession";
import type { Run, SendParams, SessionDetail } from "../../dto/sessions";
import type { RuntimeSessionMethods } from "../../methods/runtimeSession";
import { find, refuse, type Handlers } from "../handlers";
import { endRun, isActive, reportQuestion, scopeOf } from "./runs";
import { requireNoStop, whileUnlocked, type DesktopState } from "./state";

const LIVE = "omp";
const EFFORTS = ["low", "medium", "high"];
type Waiting = { steering: string[]; queued: string[]; commands: Map<string, string> };

/** Whether every question has one answer: of its options, or text. */
const answersAll = ({ questions }: OpenQuestions, reply: RuntimeReply): boolean =>
  reply.type === "cancelled" ||
  (reply.answers.length === questions.length &&
    questions.every(({ id, options, multiple }) => {
      const { selected = [], text } = reply.answers.find((answer) => answer.id === id) ?? {};
      const isOffered = selected.every((label) => options.some((option) => option.label === label));
      const isEmpty = !selected.length && !text?.trim();
      return isOffered && !isEmpty && (multiple || selected.length <= 1);
    }));

export function runtimeSessionHandlers(
  state: DesktopState,
  send: (params: SendParams) => Run,
): Handlers<RuntimeSessionMethods> {
  /** What waits for each run, and the message each command gave it. */
  const waiting = new Map<string, Waiting>();
  const efforts = new Map<string, string>();

  const byId = (id: string) =>
    find(state.conversations, (session) => session.id === id, "conversation");
  const live = (id: string) => {
    const session = byId(id);
    if (session.runtime_id === LIVE) return session;
    return refuse("unavailable", "The runtime does not offer open sessions", {
      reason: "unsupported",
    });
  };
  const activeRun = ({ runs }: SessionDetail) =>
    runs.findLast((run) => run.parent_run_id === null && isActive(run));
  const runningTurn = (session: SessionDetail) =>
    activeRun(session) ??
    refuse("conflict", "This conversation has no running turn", { reason: "no_running_turn" });
  const waitsFor = (run: string): Waiting =>
    waiting.get(run) ?? { steering: [], queued: [], commands: new Map() };

  const answer = (session: SessionDetail): RuntimeSession => {
    const run = activeRun(session) ?? null;
    const { steering, queued } = waitsFor(run?.id ?? "");
    const can = session.runtime_id === LIVE;
    return {
      runtime_id: session.runtime_id ?? null,
      run,
      capabilities: {
        live_session: can,
        steer: can,
        queue: can,
        questions: false,
        interrupt: can,
        set_model: can,
        efforts: can && session.runs.length ? EFFORTS : [],
        commands: false,
      },
      model_id: session.model_id,
      effort: efforts.get(session.id) ?? null,
      steering,
      queued,
      questions: (run && state.questions.get(run.id)) ?? [],
    };
  };
  const deliver =
    (how: "steering" | "queued") =>
    ({ session_id, content, command_id }: RuntimeMessage) => {
      if (!content.trim() || !command_id)
        refuse("invalid_argument", "A message needs text", { reason: "invalid_request" });
      const session = live(session_id);
      requireNoStop(state);
      const run = runningTurn(session);
      const waits = waitsFor(run.id);
      const given = waits.commands.get(command_id);
      if (given === `${how} ${content}`) return run;
      if (given !== undefined)
        refuse("conflict", "The command id was used for another message", { reason: "conflict" });
      waits.commands.set(command_id, `${how} ${content}`);
      waits[how] = [...waits[how], content];
      waiting.set(run.id, waits);
      const { steering, queued } = waits;
      const data = { agent_id: run.id, steering, queued };
      state.events.emit({ type: "agent.queue", data }, scopeOf(session));
      return run;
    };

  return whileUnlocked<Handlers<RuntimeSessionMethods>>(state, {
    "runtime.session.get": ({ session_id }) => answer(byId(session_id)),
    "runtime.session.send": (params) => {
      live(params.session_id);
      return send(params);
    },
    "runtime.session.steer": deliver("steering"),
    "runtime.session.queue": deliver("queued"),
    "runtime.session.interrupt": ({ session_id, run_id }) => {
      const session = live(session_id);
      const run = runningTurn(session);
      if (run_id !== undefined && run_id !== run.id)
        refuse("conflict", "This conversation has no running turn", { reason: "no_running_turn" });
      const { steering, queued } = waitsFor(run.id);
      waiting.delete(run.id);
      endRun(state, { session, run }, "cancelled");
      return { run, messages: [...steering, ...queued] };
    },
    "runtime.session.answer": ({ session_id, request_id, reply }) => {
      const session = live(session_id);
      const run = activeRun(session);
      const asked = (run && state.questions.get(run.id)) ?? [];
      const open = asked.find((request) => request.request_id === request_id);
      if (!run || !open)
        return refuse("conflict", "This question is not open any more, so it takes no answer", {
          reason: "question_closed",
        });
      if (!answersAll(open, reply))
        refuse("invalid_argument", "Every question needs one answer: one of its options, or text", {
          reason: "invalid_request",
        });
      state.questions.set(run.id, asked.filter((request) => request !== open));
      const status = reply.type === "answers" ? "answered" : "cancelled";
      reportQuestion(state, { session, run }, { request_id, status, questions: [] });
      return run;
    },
    "runtime.session.set_model": ({ session_id, model_id }) => {
      const session = live(session_id);
      session.model_id = model_id;
      return answer(session);
    },
    "runtime.session.set_effort": ({ session_id, effort }) => {
      const session = live(session_id);
      if (session.runs.length && !EFFORTS.includes(effort))
        refuse("invalid_argument", "This model does not have this effort", {
          reason: "effort_unsupported",
        });
      efforts.set(session_id, effort);
      return answer(session);
    },
  });
}
