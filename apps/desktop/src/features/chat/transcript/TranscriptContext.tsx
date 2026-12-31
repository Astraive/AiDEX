import { createContext, useContext } from "react";
import type { ArtifactMeta, PlanStatus } from "@aidex/client/dto/artifacts";
import type { QuestionRequest } from "@aidex/client/dto/events";
import type { RuntimeReply } from "@aidex/client/dto/runtimeSession";
import type { Approval, HistoryScope, Run } from "@aidex/client/dto/sessions";
import type { SkillSummary } from "@aidex/client/dto/skills";

/** An artifact a transcript row refers to; `meta` when the row already has it. */
export type ArtifactRef = { id: string; name: string; meta?: ArtifactMeta };

/** Plan card actions, offered only in an open thread. */
export type PlanActions = {
  /** Switches the conversation to Agent mode and sends "Implement this plan:" with the plan. */
  implement: (markdown: string) => void;
  /** Starts a new Agent chat in the same project with that message. */
  implementInNewChat: (markdown: string) => void;
  disabled: boolean;
};

/** Going on after a run that did not complete. Each is absent when it is not possible. */
export type RunActions = {
  /** Sends the message the run answered once more. */
  retry?: (run: Run) => void;
  /** Goes on where an interrupted run stopped. */
  resume?: (run: Run) => void;
  disabled: boolean;
};

export type TranscriptEnvironment = {
  /** Where the messages come from, for reading long content in full. */
  scope: HistoryScope;
  openLink: (url: string) => void;
  openArtifact: (artifact: ArtifactRef) => void;
  downloadArtifact: (id: string) => void;
  /**
   * A plan's current status (a newer plan supersedes it); undefined while unknown. When this is set,
   * plan cards offer Implement only for plans it reports as active.
   */
  planStatus?: (id: string) => PlanStatus | undefined;
  planActions?: PlanActions;
  runActions?: RunActions;
  /** Details of an invoked skill id, for chip tooltips. */
  skill?: (id: string) => SkillSummary | undefined;
};

const TranscriptContext = createContext<TranscriptEnvironment | null>(null);

/** Every row reads this, so pass the same object until something in it changes. */
export const TranscriptProvider = TranscriptContext.Provider;

export function useTranscript(): TranscriptEnvironment {
  const environment = useContext(TranscriptContext);
  if (!environment) throw new Error("useTranscript must be used inside TranscriptProvider");
  return environment;
}

/** The answers to the requests and questions of a thread. Its own context, so that deciding draws no other row anew. */
export type Decisions = {
  /** The approval that takes the focus when it appears: the first one that waits. */
  first?: string;
  /** The project the thread works in. */
  workspace?: { name: string; path?: string };
  isBusy: (id: string) => boolean;
  /** Why nobody can answer right now, whatever the request. */
  unavailable?: string;
  /** Why the last answer to a request was not accepted. */
  errorOf: (id: string) => string | undefined;
  /** `shown`: the request as it was on the screen. */
  decide: (shown: Approval, approved: boolean) => void;
  reply: (request: QuestionRequest, reply: RuntimeReply) => void;
};

const DecisionsContext = createContext<Decisions | null>(null);
export const DecisionsProvider = DecisionsContext.Provider;

/** Absent where requests can only be read, as in the history of a run. */
export const useDecisions = (): Decisions | null => useContext(DecisionsContext);
