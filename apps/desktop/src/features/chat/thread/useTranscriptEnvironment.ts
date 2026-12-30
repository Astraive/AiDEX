import { useMemo } from "react";
import type { AidexMessage, ChatSession } from "@aidex/client/chat";
import type { Run } from "@aidex/client/dto/sessions";
import { call } from "@aidex/client/rpc";
import { useNavigation } from "../../../app/providers/navigation";
import { usePreferences } from "../../../app/providers/preferences";
import { useStable } from "../../../hooks/useStable";
import { useArtifactDownload } from "../artifacts/useArtifactDownload";
import { canResume } from "../canResume";
import { useRuntimeDescriptor } from "../continuation/engineCapabilities";
import type { ArtifactRef, TranscriptEnvironment } from "../transcript/TranscriptContext";
import { useOpenLink } from "../transcript/useOpenLink";
import type { useConversationExtensions } from "../useConversationExtensions";
import { messageToRepeat } from "./deliver";
import { cannotUseTools } from "./modes";
import type { SendOptions } from "./useSendMessage";
import type { ThreadChanges } from "./useThreadChanges";
import type { ThreadSetup } from "./useThreadSetup";

type Options = {
  session: ChatSession | undefined;
  setup: ThreadSetup;
  changes: ThreadChanges;
  messages: readonly AidexMessage[];
  /** The run of the newest message. */
  run: Run | undefined;
  extensions: Pick<ReturnType<typeof useConversationExtensions>, "planStatus" | "skill">;
  /** Nothing can be sent now. */
  isDisabled: boolean;
  send: (text: string, options?: SendOptions) => Promise<boolean>;
  openArtifact: (artifact: ArtifactRef) => void;
};

const planMessage = (markdown: string): string => `Implement this plan:\n\n${markdown}`;

/** What the rows of a thread can do. The same object until something in it changes, so that no row is drawn anew. */
export function useTranscriptEnvironment(options: Options): TranscriptEnvironment {
  const { setup, messages, run, extensions, isDisabled } = options;
  const { threadId, isExternal, runtimeId } = setup;
  const preferences = usePreferences();
  const { navigate } = useNavigation();
  const openLink = useOpenLink();
  const downloadArtifact = useArtifactDownload();
  // Asked only once a run of an external runtime was interrupted, since only the runtime knows.
  const descriptor = useRuntimeDescriptor(runtimeId, isExternal && run?.status === "interrupted");
  const isResumable = canResume(run, isExternal, descriptor);
  const isRepeatable = run !== undefined && messageToRepeat(messages, run) !== undefined;

  const act = useStable({
    openArtifact: options.openArtifact,
    /** Changes this thread to Agent and sends it the plan. */
    implement: (markdown: string) => {
      const { changes } = options;
      if (!setup.workspaceId) changes.setError("Choose a project before starting Agent mode.");
      else if (cannotUseTools(setup))
        changes.setError(`${setup.current.name} cannot use agent tools. Choose a model with tool calling to implement the plan.`);
      else void options.send(planMessage(markdown), { mode: "agent" });
    },
    /** A new thread in the same project sends the plan by itself. */
    implementInNewChat: (markdown: string) => {
      preferences.setPendingPrompt(planMessage(markdown));
      preferences.setPendingWorkspaceId(setup.workspaceId || null);
      navigate({ page: "agent" });
    },
    retry: ({ id }: Run) => {
      const again = messageToRepeat(messages, { id });
      if (again) void options.send(again.text, { sent: again.sent });
    },
    resume: ({ id }: Run) =>
      void options.changes.act(async () => {
        await call("run.resume", { id });
        await options.session?.reconnect();
      }),
  });

  const { planStatus, skill } = extensions;
  return useMemo(
    () => ({
      scope: { session_id: threadId },
      openLink,
      openArtifact: act.openArtifact,
      downloadArtifact,
      planStatus,
      planActions: { implement: act.implement, implementInNewChat: act.implementInNewChat, disabled: isDisabled },
      runActions: {
        retry: isRepeatable ? act.retry : undefined,
        resume: isResumable ? act.resume : undefined,
        disabled: isDisabled,
      },
      skill,
    }),
    [threadId, openLink, act, downloadArtifact, planStatus, skill, isDisabled, isRepeatable, isResumable],
  );
}
