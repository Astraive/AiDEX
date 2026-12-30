import type {
  RuntimeCommand,
  RuntimeCompaction,
  RuntimeMessage,
  RuntimeReply,
  RuntimeSession,
} from "../dto/runtimeSession";
import type { Run } from "../dto/sessions";

/**
 * Live control of an external runtime: what a client does while its turn runs. A refusal names its
 * cause in `data.reason`; `unsupported` means that the runtime keeps no session open.
 */
export type RuntimeSessionMethods = {
  /** Works for every conversation. Read it to follow a conversation whose events were missed. */
  "runtime.session.get": { params: { session_id: string }; result: RuntimeSession };
  /** What a message can start with. Empty until the runtime has run once since the daemon started. */
  "runtime.session.commands": {
    params: { session_id: string };
    result: { commands: RuntimeCommand[] };
  };
  /** Starts a turn, as `message.send` does. */
  "runtime.session.send": { params: RuntimeMessage; result: Run };
  /**
   * The running turn gets the message at its next step. `delivery_unknown` when the runtime did not
   * say whether it takes it: it still can, so do not offer to send it again before the turn ends.
   */
  "runtime.session.steer": { params: RuntimeMessage; result: Run };
  /** The message follows once the running turn has nothing more to do. */
  "runtime.session.queue": { params: RuntimeMessage; result: Run };
  /**
   * Has the runtime go on with a summary of the conversation, in a turn of its own. The conversation
   * itself keeps every message.
   */
  "runtime.session.compact": { params: RuntimeCompaction; result: Run };
  /**
   * Ends the running turn, and only that of `run_id` when it is given. `messages` are the ones the
   * turn did not take up: give them back to the user.
   */
  "runtime.session.interrupt": {
    params: { session_id: string; run_id?: string };
    result: { run: Run; messages: string[] };
  };
  /**
   * `question_closed` when it was answered, withdrawn, or its run has ended. An agent that needs the
   * answer cannot go on without it, so `cancelled` can end the turn.
   */
  "runtime.session.answer": {
    params: { session_id: string; request_id: string; reply: RuntimeReply };
    result: Run;
  };
  /** From the next model call on, also in the running turn. */
  "runtime.session.set_model": {
    params: { session_id: string; model_id: string };
    result: RuntimeSession;
  };
  "runtime.session.set_effort": {
    params: { session_id: string; effort: string };
    result: RuntimeSession;
  };
};
