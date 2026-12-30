import type { Conversation } from "@aidex/client/chat";
import type { AttachmentRef } from "@aidex/client/dto/attachments";
import { useNavigation } from "../../../app/providers/navigation";
import { usePreferences } from "../../../app/providers/preferences";
import { useRpc } from "../../../hooks/useRpc";
import { useProviderCatalog } from "../../model-manager/catalog/ProviderCatalog";
import { ArtifactsDialog } from "../artifacts/ArtifactsDialog";
import { useArtifactDownload } from "../artifacts/useArtifactDownload";
import { ProjectFileDialog } from "../attachments/ProjectFileDialog";
import type { useConversationAttachments } from "../attachments/useConversationAttachments";
import { ContinueAsAgentDialog } from "../continuation/ContinueAsAgentDialog";
import { agentModelOptions, carriedAttachments, type AgentContinuation } from "../continuation/agentContinuation";
import { useShellNeedsFullAccess } from "../continuation/engineCapabilities";
import { ConversationSettingsDialog } from "../ConversationSettingsDialog";
import { fallbackModelOptions } from "../sessionSettings";
import type { ThreadChanges } from "../thread/useThreadChanges";
import type { ThreadSetup } from "../thread/useThreadSetup";
import type { ArtifactRef } from "../transcript/TranscriptContext";
import { useOpenLink } from "../transcript/useOpenLink";
import { ModeDialog } from "./ModeDialog";
import { ProjectDialog } from "./ProjectDialog";

/** The dialog that is open. `artifacts`: all of them, or the one that was asked for. */
export type ThreadDialog =
  | { name: "mode" | "project" | "attach" | "continue" | "settings" }
  | { name: "artifacts"; artifact: ArtifactRef | null };

type Props = {
  dialog: ThreadDialog | undefined;
  onOpen: (dialog: ThreadDialog) => void;
  onClose: () => void;
  setup: ThreadSetup;
  changes: ThreadChanges;
  attachments: ReturnType<typeof useConversationAttachments>;
  /** What the messages shown were sent with, until the list of the whole thread was read. */
  shownAttachments: readonly AttachmentRef[];
  /** Nothing can be changed now. */
  isDisabled: boolean;
  /** A run works on the thread. */
  isRunning: boolean;
  onReviewTrust: () => Promise<boolean>;
  onContinueHere: (choice: AgentContinuation) => Promise<void>;
  onContinueInNewChat: (choice: AgentContinuation) => Promise<void>;
};

/** The dialogs of a thread, one at a time. */
export function ThreadDialogs({ dialog, onOpen, onClose, setup, changes, attachments, ...props }: Props) {
  const { threadId, conversation, resolved, current } = setup;
  const { navigate } = useNavigation();
  const preferences = usePreferences();
  const catalog = useProviderCatalog();
  const openLink = useOpenLink();
  const downloadArtifact = useArtifactDownload();
  const name = dialog?.name;
  const isContinuing = name === "continue";
  const shellNeedsFullAccess = useShellNeedsFullAccess(isContinuing || name === "mode");
  // The transcript may show only the end of the thread.
  const sent = useRpc("attachment.list", { session_id: threadId ?? "", limit: 200 }, { enabled: isContinuing && !!threadId });
  const providerName = (key: string) => catalog.providerFor(key)?.name;
  const projects = setup.projects ?? [];
  const addProject = () => navigate({ page: "workspace-create" });

  return (
    <>
      <ModeDialog
        open={name === "mode"}
        onClose={onClose}
        setup={setup}
        changes={changes}
        isDisabled={props.isDisabled}
        shellNeedsFullAccess={shellNeedsFullAccess}
        onContinueAsAgent={() => onOpen({ name: "continue" })}
        onReviewTrust={props.onReviewTrust}
      />
      <ProjectDialog open={name === "project"} onClose={onClose} setup={setup} changes={changes} isDisabled={props.isDisabled} />
      <ProjectFileDialog
        open={name === "attach"}
        onClose={onClose}
        workspaces={projects}
        workspacesError={setup.projectsError}
        defaultWorkspaceId={setup.workspaceId}
        onAttach={(id, path, project) => {
          const problem = attachments.draft.addProjectFile(id, path, project);
          if (problem) changes.setError(problem);
        }}
        onAddWorkspace={addProject}
      />
      <ContinueAsAgentDialog
        open={isContinuing}
        onClose={onClose}
        workspaces={projects}
        workspacesError={setup.projectsError}
        workspaceIds={[conversation?.workspace_id, preferences.workspaceId]}
        models={
          isContinuing
            ? agentModelOptions({
                models: catalog.models,
                findModel: catalog.findModel,
                providerName,
                current: { key: resolved.key, name: current.name, descriptor: resolved.model },
              })
            : []
        }
        modelKeys={[resolved.key]}
        currentModelName={current.name}
        currentModelState={resolved.state}
        carried={carriedAttachments(sent.data?.attachments ?? props.shownAttachments)}
        composerAttachments={attachments.items.length}
        shellNeedsFullAccess={shellNeedsFullAccess}
        onAddWorkspace={addProject}
        onContinueHere={props.onContinueHere}
        onContinueInNewChat={props.onContinueInNewChat}
      />
      {conversation ? (
        <Settings open={name === "settings"} onClose={onClose} setup={setup} changes={changes} conversation={conversation} isRunning={props.isRunning} />
      ) : null}
      {threadId ? (
        <ArtifactsDialog
          open={dialog?.name === "artifacts"}
          sessionId={threadId}
          artifact={dialog?.name === "artifacts" ? dialog.artifact : null}
          onClose={onClose}
          onOpenLink={openLink}
          onDownload={downloadArtifact}
        />
      ) : null}
    </>
  );
}

type SettingsProps = Pick<Props, "onClose" | "setup" | "changes" | "isRunning"> & { open: boolean; conversation: Conversation };

function Settings({ open, onClose, setup, changes, isRunning, conversation }: SettingsProps) {
  const { settings } = usePreferences();
  const catalog = useProviderCatalog();
  const fallback_model = conversation.fallback_model ?? null;
  return (
    <ConversationSettingsDialog
      open={open}
      onClose={onClose}
      settings={{
        instructions: conversation.instructions ?? "",
        fallback_model,
        max_steps: conversation.max_steps ?? settings.max_steps,
        max_tokens: conversation.max_tokens ?? settings.max_tokens,
      }}
      external={setup.isExternal}
      fallbackOptions={
        open && !setup.isExternal
          ? fallbackModelOptions({
              models: catalog.models,
              findModel: catalog.findModel,
              providerName: (key) => catalog.providerFor(key)?.name,
              agent: setup.mode === "agent",
              primaryKey: setup.resolved.key,
              current: fallback_model,
            })
          : []
      }
      locked={isRunning}
      onSave={changes.saveSettings}
    />
  );
}
