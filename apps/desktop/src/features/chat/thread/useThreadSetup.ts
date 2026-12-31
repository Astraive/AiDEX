import { useEffect, useState } from "react";
import type { Conversation } from "@aidex/client/chat";
import type { ConversationMode, PermissionMode, SessionConfig } from "@aidex/client/dto/sessions";
import { usePreferences } from "../../../app/providers/preferences";
import { usePoll } from "../../../hooks/usePoll";
import { useRpc } from "../../../hooks/useRpc";
import { errorText } from "../../../lib/errorText";
import { isExternalRuntime, modelTargetOf, parseModelKey, type ModelTarget } from "../../model-manager/catalog/modelKeys";
import { useProviderCatalog } from "../../model-manager/catalog/ProviderCatalog";
import { describeCurrentModel } from "../currentModel";
import { resolveConversationModel, type ResolvedConversationModel } from "../resolveConversationModel";
import { buildSessionConfig, runtimePermission, runtimePermissions, sessionTargetOf } from "../sessionConfig";
import type { SessionSettings } from "../sessionSettings";

/** What someone chose for a thread that has no conversation yet. The rest are defaults. */
export type NewThread = {
  mode?: ConversationMode;
  workspaceId?: string;
  permission?: PermissionMode;
  modelKey?: string;
};

export type SetupChanges = {
  mode?: ConversationMode;
  workspaceId?: string;
  target?: ModelTarget;
  permission?: PermissionMode;
  /** New instructions, fallback, or limits (Conversation settings). */
  settings?: SessionSettings;
};

type Options = {
  threadId: string | undefined;
  /** The thread as it is saved. Its own values are used, never the ones chosen for a new thread. */
  conversation: Conversation | undefined;
  /** The mode a new thread starts in. */
  initialMode: ConversationMode;
};

const LOADING: ResolvedConversationModel = { key: null, state: "none", origin: "session" };

/** The model, mode, project and permissions a thread works with, and the full configuration they make. */
export function useThreadSetup({ threadId, conversation, initialMode }: Options) {
  const preferences = usePreferences();
  const catalog = useProviderCatalog();
  const workspaces = useRpc("workspace.list");
  // A failed project list is read again: until it answers, the project of the thread is not known, and
  // changes to its model, mode, and project are refused.
  usePoll(workspaces.refetch, 5000, { enabled: !!workspaces.error });
  const projects = workspaces.data?.workspaces;
  /** Why they are not there, in words for people. */
  const projectsError = workspaces.error ? `Projects could not be read. ${errorText(workspaces.error)}` : undefined;
  const [chosen, setChosen] = useState<NewThread>(() => ({ workspaceId: preferences.pendingWorkspaceId ?? undefined }));

  const isLoading = !!threadId && !conversation;
  const resolved = isLoading
    ? LOADING
    : resolveConversationModel({
        session: conversation,
        draftKey: chosen.modelKey,
        preferenceKey: preferences.modelId,
        registryDefault: catalog.registryDefault,
        models: catalog.chatModels,
        inference: catalog.inference,
        runtimes: catalog.runtimes,
      });
  const current = describeCurrentModel(resolved, catalog);
  const model = parseModelKey(resolved.key);
  const runtimeId = model?.kind === "runtime" ? model.runtimeId : null;
  const isExternal = runtimeId !== null;
  const preferredPermission = preferences.settings.permission_mode ?? "supervised";
  const offeredTo = (id: string | null) => runtimePermissions(id, catalog.runtimes, catalog.runtimeDrivers);

  // A project can be saved by its id or by its name.
  const projectOf = (value: string | null | undefined) =>
    value ? projects?.find(({ id, name }) => id === value || name === value) : undefined;
  const defaultProject = initialMode === "chat" ? undefined : projectOf(preferences.workspaceId)?.id;
  const workspaceId = conversation
    ? (projectOf(conversation.workspace_id)?.id ?? "")
    : (chosen.workspaceId ?? defaultProject ?? "");
  // External runtimes run only as agents.
  const mode = conversation?.mode ?? (isExternal ? "agent" : (chosen.mode ?? initialMode));
  const permission =
    conversation?.permission_mode ??
    (isExternal
      ? runtimePermission(chosen.permission ?? preferredPermission, offeredTo(runtimeId))
      : (chosen.permission ?? preferredPermission));

  // The default project of new threads was removed.
  useEffect(() => {
    if (preferences.loaded && projects && preferences.workspaceId && !projectOf(preferences.workspaceId))
      preferences.setWorkspaceId("");
  }, [preferences.loaded, preferences.workspaceId, projects]);

  /** The model a configuration names: the one of the thread, else the choice for a new one. */
  const currentTarget = (): ModelTarget => {
    if (conversation) return sessionTargetOf(conversation);
    if (resolved.state === "ready" && model) return modelTargetOf(model);
    throw new Error(
      resolved.state === "none"
        ? "Choose a model first."
        : `${current.name} is not available right now. Choose another model.`,
    );
  };

  /** The whole configuration with `changes`. Throws when it cannot run, with why in words for people. */
  const configuration = (changes: SetupChanges = {}, title = ""): SessionConfig => {
    if (isLoading) throw new Error("The thread is still loading.");
    // The project of the thread is not known yet, and a write would take it away.
    if (threadId && !projects)
      throw new Error(projectsError ?? "Projects are still loading. Try again in a moment.");
    const target = changes.target ?? currentTarget();
    // The daemon refuses what a runtime does not offer, but only on the next run.
    const toRuntime = isExternalRuntime(target.runtime_id);
    const wanted = changes.permission ?? permission;
    return buildSessionConfig({
      session: conversation,
      defaults: preferences.settings,
      title,
      mode: toRuntime ? "agent" : (changes.mode ?? mode),
      workspaceId: changes.workspaceId ?? workspaceId,
      isRegisteredWorkspace: (id) => !!projects?.some((project) => project.id === id),
      target,
      permission: toRuntime ? runtimePermission(wanted, offeredTo(target.runtime_id ?? null)) : wanted,
      overrides: changes.settings,
    });
  };

  return {
    threadId,
    conversation,
    isLoading,
    mode,
    permission,
    preferredPermission,
    /** The permission modes to choose from. Absent for AiDEX's own agent, which has all of them. */
    offeredPermissions: isExternal ? (offeredTo(runtimeId) ?? [permission]) : undefined,
    workspaceId,
    project: projectOf(workspaceId),
    projects,
    projectsError,
    projectOf,
    resolved,
    model,
    current,
    runtimeId,
    isExternal,
    /** It runs programs of a project only once someone trusts them. */
    asksForTrust: catalog.runtimes.find(({ id }) => id === runtimeId)?.driver === "omp",
    choose: (choice: NewThread) => setChosen((before) => ({ ...before, ...choice })),
    configuration,
  };
}

export type ThreadSetup = ReturnType<typeof useThreadSetup>;
