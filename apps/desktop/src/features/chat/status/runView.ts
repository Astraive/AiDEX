// What a thread is doing, and how much of that reaches this window. Pure, so the rules can be tested.
import type { AidexMessage, ChatSessionState } from "@aidex/client/chat";
import type { QuestionRequest } from "@aidex/client/dto/events";
import type { Approval, Run } from "@aidex/client/dto/sessions";
import { isBusy } from "../../../lib/threads";
import { isAnswering, type AnswerStatus } from "../chats/chatConnection";

export type RunView =
  /** Nothing is going on. */
  | { state: "idle" }
  /** A message is on its way. */
  | { state: "sending" }
  /** The run works, or waits for an answer to `waiting` requests and questions. */
  | { state: "working" | "waiting"; run: Run; waiting: number }
  /** The run goes on, and what it does is not shown, because someone stopped following it. */
  | { state: "away"; run: Run }
  /** The connection is gone. `run`: the one that was working when it went, if there was one. */
  | { state: "lost"; run?: Run };

export type RunFacts = {
  messages: readonly AidexMessage[];
  conversation: ChatSessionState["conversation"];
  status: AnswerStatus;
  isLost: boolean;
};

/** The run of the newest message: as it is shown, or as it was read, whichever is newer. */
export function latestRun({ messages, conversation }: Pick<RunFacts, "messages" | "conversation">): Run | undefined {
  const shown = messages.at(-1)?.metadata?.run;
  const read = conversation?.runs.findLast(({ parent_run_id }) => !parent_run_id);
  if (!shown || !read) return shown ?? read;
  if (shown.id !== read.id) return read.created_at > shown.created_at ? read : shown;
  return read.updated_at > shown.updated_at ? read : shown;
}

/** Requests that wait for an answer. A run that is over cannot hear one any more. */
export function pendingApprovals(conversation: RunFacts["conversation"]): Approval[] {
  const over = new Set(conversation?.runs.filter((run) => !isBusy(run)).map(({ id }) => id));
  return conversation?.approvals.filter(({ status, run_id }) => status === "pending" && !over.has(run_id)) ?? [];
}

/** What the run of the newest message asked, and nobody answered yet. */
export const openQuestions = (messages: readonly AidexMessage[]): readonly QuestionRequest[] =>
  messages.at(-1)?.metadata?.live?.questions ?? [];

export function runView(facts: RunFacts): RunView {
  const run = latestRun(facts);
  const isActive = run !== undefined && isBusy(run);
  if (facts.isLost) return isActive ? { state: "lost", run } : { state: "lost" };
  const isFollowed = isAnswering(facts.status);
  if (!isActive) return { state: isFollowed ? "sending" : "idle" };
  if (!isFollowed) return { state: "away", run };
  const waiting = pendingApprovals(facts.conversation).length + openQuestions(facts.messages).length;
  return { state: waiting > 0 || run.status === "waiting_approval" ? "waiting" : "working", run, waiting };
}
