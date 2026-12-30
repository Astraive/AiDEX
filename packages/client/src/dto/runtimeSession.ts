import type { Question } from "./events";
import type { Run } from "./sessions";

/** What the runtime of a conversation can do while its session is open. Do not offer the rest. */
export type RuntimeCapabilities = {
  live_session: boolean;
  steer: boolean;
  queue: boolean;
  questions: boolean;
  interrupt: boolean;
  set_model: boolean;
  /** What `runtime.session.set_effort` takes, lowest first; empty until the runtime has run. */
  efforts: string[];
  commands: boolean;
};
/** A command of the runtime. A message that starts with `/name` runs it. */
export type RuntimeCommand = {
  /** Without the slash. */
  name: string;
  /** Other names for it. */
  aliases?: string[];
  description?: string;
  /** What to write after the name. */
  input_hint?: string;
};
/** The questions of one request that nobody answered yet. */
export type OpenQuestions = { request_id: string; questions: Question[] };

/** The external runtime of a conversation as it is now. */
export type RuntimeSession = {
  /** `null` for a conversation AiDEX answers itself. */
  runtime_id: string | null;
  /** The active run. */
  run: Run | null;
  capabilities: RuntimeCapabilities;
  model_id: string;
  /** The effort in use, or the one chosen for the next turn. */
  effort: string | null;
  /** Messages that join the running turn, and those that follow it, in their order. */
  steering: string[];
  queued: string[];
  questions: OpenQuestions[];
};

export type RuntimeMessage = {
  session_id: string;
  content: string;
  /** New for every message. The same call again gives the message once. */
  command_id: string;
};
export type RuntimeAnswer = {
  /** The question's `id`. */
  id: string;
  /** Labels of the options chosen, at most one unless the question is `multiple`. */
  selected?: string[];
  /** What the user typed. */
  text?: string | null;
};
export type RuntimeReply =
  | { type: "answers"; answers: RuntimeAnswer[] }
  | { type: "cancelled" };
