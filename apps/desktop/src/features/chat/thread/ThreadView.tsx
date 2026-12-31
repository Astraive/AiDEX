import { useMemo, useRef, useState } from "react";
import { FileDropZone } from "@aidex/ui/components";
import type { MessageScrollerHandle } from "@aidex/ui/chat";
import { ThreadLayout } from "@aidex/ui/desktop";
import type { ConversationMode } from "@aidex/client/dto/sessions";
import { ErrorKind } from "@aidex/client/errors";
import { useNavigation } from "../../../app/providers/navigation";
import { usePreferences } from "../../../app/providers/preferences";
import { useThreads } from "../../../app/providers/threads";
import { useAidexStatus } from "../../../hooks/useAidexStatus";
import { useDecisions } from "../../approvals/useDecisions";
import { HomeStart } from "../../home/HomeStart";
import { useConversationAttachments } from "../attachments/useConversationAttachments";
import { useThreadChat } from "../chats/useThreadChat";
import { ThreadComposer } from "../composer/ThreadComposer";
import { useWebSearchToggle } from "../composer/useWebSearchToggle";
import { draftWithInstruction, type AgentContinuation } from "../continuation/agentContinuation";
import { transcriptDividers } from "../continuation/transcriptDividers";
import { ThreadDialogs, type ThreadDialog } from "../dialogs/ThreadDialogs";
import { latestRun, openQuestions, pendingApprovals } from "../status/runView";
import { ThreadStatus } from "../status/ThreadStatus";
import { UnsentMessage } from "../status/UnsentMessage";
import { useRunFollowing } from "../status/useRunFollowing";
import { ThreadTranscript } from "../transcript/ThreadTranscript";
import { DecisionsProvider, TranscriptProvider, type Decisions } from "../transcript/TranscriptContext";
import { questionId } from "../transcript/transcriptItems";
import { useWorkspaceTrust } from "../trust/useWorkspaceTrust";
import { WorkspaceTrustDialog } from "../trust/WorkspaceTrustDialog";
import { useConversationExtensions } from "../useConversationExtensions";
import { ThreadActions } from "./ThreadActions";
import { ThreadBody } from "./ThreadBody";
import { ThreadNotices } from "./ThreadNotices";
import { useArrivalPrompt } from "./useArrivalPrompt";
import { useContinueAsAgent } from "./useContinueAsAgent";
import { EXTERNAL_ATTACH_REASON, useSendMessage, type SendOptions } from "./useSendMessage";
import { useThreadChanges } from "./useThreadChanges";
import { useThreadFocus } from "./useThreadFocus";
import { useThreadReadiness } from "./useThreadReadiness";
import { useThreadSetup } from "./useThreadSetup";
import { useTranscriptEnvironment } from "./useTranscriptEnvironment";
import { useUnsent } from "./useUnsent";

const NO_CORE = "AiDEX Core is not running, so nobody can hear your answer. Start it to go on.";

/** A thread, or a new one, which gets its conversation with the first message. */
export function ThreadView({ initialMode }: { initialMode: ConversationMode }) {
  const { route } = useNavigation();
  const { daemonRunning } = useAidexStatus();
  const threadId = route.id;
  // The sidebar knows the title before the thread is read.
  const { threads } = useThreads();
  const listed = threads.items?.find(({ id }) => id === threadId);
  const chat = useThreadChat(threadId);
  const { session, state, messages } = chat;
  const { conversation, unsent } = state;

  const setup = useThreadSetup({ threadId, conversation, initialMode });
  const changes = useThreadChanges(setup, session);
  const { ready, notReady } = useThreadReadiness(setup);
  const { view, stop, leave, follow } = useRunFollowing(chat, changes, listed);
  const { pendingPrompt } = usePreferences();
  const [draft, setDraft] = useState(pendingPrompt ?? "");
  const [dialog, setDialog] = useState<ThreadDialog>();
  const attachments = useConversationAttachments(threadId);
  const webSearch = useWebSearchToggle(threadId);
  const extensions = useConversationExtensions({ sessionId: threadId, workspaceId: setup.project?.id, messages });
  const trust = useWorkspaceTrust();

  const titleRef = useRef<HTMLHeadingElement>(null);
  const scrollerRef = useRef<MessageScrollerHandle>(null);
  const { textareaRef, statusRef, stopRef, focusComposer } = useThreadFocus();

  const { send, isSending, attachmentBlock } = useSendMessage({
    session,
    setup,
    notReady,
    changes,
    attachments,
    webSearch,
    isWebAvailable: extensions.web.available,
    skills: extensions.skills,
    confirmTrust: trust.confirm,
  });
  const sendAndShow = (text: string, options?: SendOptions) => {
    scrollerRef.current?.scrollToLatest();
    return send(text, options);
  };
  const sendDraft: Parameters<typeof ThreadComposer>[0]["onSend"] = async (text, picked) => {
    const isThere = await sendAndShow(text, { picked });
    if (isThere) setDraft("");
    return isThere;
  };
  useArrivalPrompt(setup, (text) => void sendDraft(text, new Map()));
  const unsentActions = useUnsent({
    session,
    messages,
    error: chat.error,
    attachments,
    onEdit: (text) => {
      setDraft((current) => (current.trim() ? `${text}\n\n${current}` : text));
      requestAnimationFrame(focusComposer);
    },
    onError: changes.setError,
  });

  const isLocked = state.phase === "locked" || !!threads.error?.is(ErrorKind.vaultLocked);
  const isRunning = view.state !== "idle" && !(view.state === "lost" && !view.run);
  // Attachments are also held by a send that began before this screen was shown again, and by a message
  // that did not arrive, which can be sent again or edited.
  const isDisabled = changes.isBusy || isSending || (attachments.sending && !unsent) || isRunning;

  const pending = useMemo(() => pendingApprovals(conversation), [conversation]);
  const answers = useDecisions({
    pendingIds: [...pending.map(({ id }) => id), ...openQuestions(messages).map(questionId)],
    respond: async (shown, approved) => session?.respond(shown, approved),
    onNoneLeft: focusComposer,
    onLost: changes.setError,
  });
  const { project } = setup;
  const decisions = useMemo<Decisions>(
    () => ({
      ...answers,
      first: pending[0]?.id,
      workspace: project && { name: project.name, path: project.path },
      unavailable: daemonRunning ? undefined : NO_CORE,
      decide: (shown, approved) => void answers.decide(shown, approved),
      reply: (request, reply) =>
        void answers.answer(questionId(request), async () => session?.reply(request.request_id, reply)),
    }),
    [answers, pending, project?.name, project?.path, daemonRunning, session],
  );
  const environment = useTranscriptEnvironment({
    session,
    setup,
    changes,
    messages,
    run: latestRun({ messages, conversation }),
    extensions,
    isDisabled,
    send: sendAndShow,
    openArtifact: (artifact) => setDialog({ name: "artifacts", artifact }),
  });
  const { projects } = setup;
  const sourceTitle = threads.items?.find(({ id }) => id === conversation?.forked_from?.session_id)?.title;
  const dividers = useMemo(
    () =>
      conversation
        ? transcriptDividers({
            runs: conversation.runs,
            session: conversation,
            projectName: (value) => projects?.find(({ id, name }) => id === value || name === value)?.name,
            sourceTitle,
          })
        : [],
    [conversation, projects, sourceTitle],
  );

  const { continueHere, continueInNewChat } = useContinueAsAgent({
    setup,
    changes,
    session,
    onNotSent: (instruction) => setDraft((current) => draftWithInstruction(current, instruction)),
  });
  const continueThis = async (choice: AgentContinuation) => {
    const isSent = await continueHere(choice);
    setDialog(undefined);
    // The button that opened the dialog is gone. A run that began keeps the message field off.
    const isWorking = isSent && choice.instruction.trim() !== "";
    requestAnimationFrame(() => (isWorking ? titleRef.current?.focus({ preventScroll: true }) : focusComposer()));
  };

  /** Adds picked, pasted, or dropped files, and says which ones could not be added. */
  const addFiles = (files: File[]) =>
    void attachments.draft.add(files).then((problems) => problems.length && changes.setError(problems.join(" ")));
  const title = conversation?.title || listed?.title;
  const blockedReason = isLocked
    ? "Unlock the drive to send a message."
    : unsent
      ? "Send the message above again or edit it first."
      : (notReady ?? attachmentBlock);
  const hasRows = messages.length > 0 || unsent !== undefined;
  const isAtStart = !threadId && !isLocked && !hasRows && daemonRunning;
  /** The project a new thread starts in; `""` for none. */
  const pickProject = (id: string) => {
    if (!isDisabled) void changes.chooseProject(id);
  };

  return (
    <FileDropZone
      onFiles={addFiles}
      disabled={isDisabled}
      disabledReason={setup.isExternal ? EXTERNAL_ATTACH_REASON : undefined}
    >
      <ThreadLayout
        title={title || (!threadId ? "New thread" : isLocked ? "Locked thread" : "Untitled thread")}
        titleRef={titleRef}
        actions={<ThreadActions setup={setup} isDisabled={isDisabled} onOpen={setDialog} />}
        dock={
          <>
            <ThreadNotices
              setup={setup}
              start={isAtStart ? ready : undefined}
              error={dialog ? undefined : changes.error}
              isLocked={isLocked}
            />
            {isLocked ? null : (
              <ThreadStatus
                view={view}
                isBusy={changes.isBusy}
                canConnect={daemonRunning}
                statusRef={statusRef}
                stopRef={stopRef}
                onStop={stop}
                onLeave={leave}
                onFollow={follow}
              />
            )}
            <ThreadComposer
              setup={setup}
              changes={changes}
              extensions={extensions}
              webSearch={webSearch}
              attachments={attachments}
              draft={draft}
              setDraft={setDraft}
              textareaRef={textareaRef}
              isDisabled={isDisabled}
              blockedReason={blockedReason}
              onFiles={addFiles}
              onSend={sendDraft}
              onOpen={(name) => setDialog({ name })}
            />
          </>
        }
      >
        <ThreadBody
          start={isAtStart ? <HomeStart ready={ready} projectId={setup.workspaceId} onPickProject={pickProject} /> : undefined}
          isNew={!threadId}
          isLocked={isLocked}
          isOpen={session !== undefined}
          state={state}
          hasRows={hasRows}
          onRetry={follow}
        >
          {session ? (
            <TranscriptProvider value={environment}>
              <DecisionsProvider value={decisions}>
                <ThreadTranscript
                  ref={scrollerRef}
                  session={session}
                  messages={messages}
                  approvals={pending}
                  dividers={dividers}
                  older={state.older}
                  footer={
                    unsent ? (
                      <UnsentMessage
                        message={unsent}
                        error={chat.error}
                        isBusy={isDisabled || unsentActions.isSending}
                        onSendAgain={() => void unsentActions.sendAgain()}
                        onEdit={() => void unsentActions.edit()}
                      />
                    ) : undefined
                  }
                />
              </DecisionsProvider>
            </TranscriptProvider>
          ) : null}
        </ThreadBody>
      </ThreadLayout>
      <ThreadDialogs
        dialog={dialog}
        onOpen={setDialog}
        onClose={() => setDialog(undefined)}
        setup={setup}
        changes={changes}
        attachments={attachments}
        shownAttachments={messages.flatMap(({ metadata }) => metadata?.sent?.attachments ?? [])}
        isDisabled={isDisabled}
        isRunning={isRunning}
        onReviewTrust={() => trust.review(setup.runtimeId ?? "", setup.workspaceId)}
        onContinueHere={continueThis}
        onContinueInNewChat={continueInNewChat}
      />
      <WorkspaceTrustDialog
        trust={trust.question}
        runtimeName={setup.current.provider?.name ?? "This runtime"}
        projectName={project?.name ?? "the project"}
        isSaving={trust.isSaving}
        error={trust.error}
        onDecide={(trusted) => void trust.decide(trusted)}
        onClose={trust.dismiss}
      />
    </FileDropZone>
  );
}
