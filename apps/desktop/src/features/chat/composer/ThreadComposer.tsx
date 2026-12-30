import { useRef, type RefObject } from "react";
import { AttachmentTray, Composer } from "@aidex/ui/components";
import { ChatIcon, FolderIcon } from "@aidex/ui/icons";
import { IconButton, Text } from "@aidex/ui/primitives";
import type { SkillId } from "@aidex/client/dto/skills";
import { useNavigation } from "../../../app/providers/navigation";
import { useToast } from "../../../app/providers/toast";
import { useShell } from "../../../layouts/shell";
import { trayItemOf, type useConversationAttachments } from "../attachments/useConversationAttachments";
import { ConversationModelPicker } from "../ConversationModelPicker";
import { canContinueAsAgent, MODE_LABELS, modeOptions } from "../thread/modes";
import { EXTERNAL_ATTACH_REASON } from "../thread/useSendMessage";
import type { ThreadChanges } from "../thread/useThreadChanges";
import type { ThreadSetup } from "../thread/useThreadSetup";
import type { useConversationExtensions } from "../useConversationExtensions";
import type { SlashCommandId } from "./slashCommands";
import { useComposerMenu, type SlashCommandState } from "./useComposerMenu";
import type { useWebSearchToggle } from "./useWebSearchToggle";
import { WebSearchToggle } from "./WebSearchToggle";

type Props = {
  setup: ThreadSetup;
  changes: ThreadChanges;
  extensions: ReturnType<typeof useConversationExtensions>;
  webSearch: ReturnType<typeof useWebSearchToggle>;
  attachments: ReturnType<typeof useConversationAttachments>;
  draft: string;
  setDraft: (draft: string) => void;
  textareaRef: RefObject<HTMLTextAreaElement | null>;
  /** Nothing can be written now: an answer, a message or a change is on its way. */
  isDisabled: boolean;
  /** Why what is written cannot be sent. */
  blockedReason: string | undefined;
  onFiles: (files: File[]) => void;
  /** Whether the message is in the thread now. */
  onSend: (text: string, picked: ReadonlyMap<string, SkillId>) => Promise<boolean>;
  onOpen: (dialog: "mode" | "project" | "attach" | "continue") => void;
};

/** What `/` offers, as the thread can run it now. */
function slashStates({ setup, extensions, webSearch }: Pick<Props, "setup" | "extensions" | "webSearch">): SlashCommandState[] {
  const { isExternal, mode } = setup;
  const { available, reason } = extensions.web;
  const modes = modeOptions(setup).map(({ value, disabled }) => ({
    id: value,
    disabled,
    description:
      value === "agent" && canContinueAsAgent(setup)
        ? "Continue as Agent: choose a project, permissions, and a model"
        : undefined,
  }));
  const web = isExternal
    ? "This agent runtime uses its own tools"
    : !available
      ? (reason ?? "Set up web search in Extensions → Web")
      : mode !== "chat"
        ? "Plan and Agent modes search the web while it is on in Extensions → Web"
        : `Turn web search ${webSearch.on ? "off" : "on"} for this conversation`;
  return [...modes, { id: "web", disabled: isExternal || !available || mode !== "chat", description: web }, { id: "new" }];
}

/** The message field of a thread, with its attachments and what the thread works with. */
export function ThreadComposer(props: Props) {
  const { setup, changes, extensions, webSearch, attachments, draft, setDraft, textareaRef, isDisabled } = props;
  const { mode, project, isExternal, resolved } = setup;
  const { navigate } = useNavigation();
  const shell = useShell();
  const notify = useToast();
  const formRef = useRef<HTMLFormElement>(null);

  const runCommand = (id: SlashCommandId) => {
    if (id === "new") shell.startNewSession();
    else if (id === "web") webSearch.set(!webSearch.on);
    else if (id === "agent" && canContinueAsAgent(setup)) props.onOpen("continue");
    else if (id !== mode) void changes.changeMode(id);
  };
  const menu = useComposerMenu({
    draft,
    setDraft,
    textareaRef,
    anchorRef: formRef,
    skills: extensions.skills,
    skillsLoading: extensions.skillsLoading,
    skillsFailed: extensions.skillsFailed,
    skillsEnabled: !isExternal,
    commands: slashStates(props),
    onCommand: runCommand,
    onManageSkills: () => navigate({ page: "extensions", tab: "skills" }),
    onOpen: (kind) => {
      extensions.refetchSkills();
      if (kind === "command") extensions.refetchWeb();
    },
    disabled: isDisabled,
  });

  const send = async (text: string) => {
    if (await props.onSend(text, menu.picked)) menu.clearPicked();
  };
  /** A paste of 32 KiB or more becomes `pasted-text.txt` (Ctrl/Cmd+Shift+V keeps it inline). */
  const foldPaste = (text: string) => {
    const result = attachments.draft.addPaste(text);
    if ("problem" in result) changes.setError(result.problem);
    else notify(`Large paste attached as ${result.name}`);
  };

  return (
    <Composer
      ref={formRef}
      textareaRef={textareaRef}
      size="compact"
      autoFocus
      label="Message"
      value={draft}
      onValueChange={setDraft}
      onSelectionChange={menu.onSelectionChange}
      onKeyDown={menu.onKeyDown}
      suggestions={menu.suggestions}
      menu={menu.menu}
      onSubmit={resolved.state === "ready" ? (text) => void send(text) : undefined}
      disabled={isDisabled}
      onFiles={props.onFiles}
      onLargePaste={isExternal ? undefined : foldPaste}
      attachActions={[
        { id: "project", label: "From project…", icon: <FolderIcon />, onSelect: () => props.onOpen("attach") },
      ]}
      attachDisabledReason={isExternal ? EXTERNAL_ATTACH_REASON : undefined}
      canSubmitEmpty={attachments.items.length > 0}
      submitBlockedReason={props.blockedReason}
      placeholder={mode === "chat" ? "Message AiDEX…" : "Describe the task…"}
      attachments={
        attachments.items.length > 0 ? (
          <AttachmentTray
            items={attachments.items.map(trayItemOf)}
            onRemove={(key) => attachments.draft.remove(key)}
            onRetry={(key) => attachments.draft.retry(key)}
            disabled={isDisabled || attachments.sending}
          />
        ) : undefined
      }
      toolbarStart={
        <>
          <IconButton
            size="sm"
            label={`Mode: ${MODE_LABELS[mode]}`}
            icon={<ChatIcon />}
            disabled={isDisabled}
            onClick={() => props.onOpen("mode")}
          />
          <ConversationModelPicker
            value={resolved.key}
            current={setup.current}
            onSelect={(key) => void changes.selectModel(key)}
            disabled={isDisabled || setup.isLoading}
          />
          <IconButton
            size="sm"
            label={project ? `Project: ${project.name}` : "No project context"}
            icon={<FolderIcon />}
            selected={!!project}
            disabled={isDisabled}
            onClick={() => props.onOpen("project")}
          />
          {isExternal ? null : (
            <WebSearchToggle
              availability={extensions.web}
              mode={mode}
              on={webSearch.on}
              onChange={webSearch.set}
              disabled={isDisabled}
            />
          )}
          <Text as="span" tone="muted">
            {MODE_LABELS[mode]}
            {project ? ` · ${project.name}` : ""}
          </Text>
        </>
      }
    />
  );
}
