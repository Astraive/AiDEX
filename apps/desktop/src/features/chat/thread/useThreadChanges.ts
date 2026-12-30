import { useState } from "react";
import type { ChatSession } from "@aidex/client/chat";
import type { ConversationMode, PermissionMode, SessionConfig } from "@aidex/client/dto/sessions";
import { toAidexError } from "@aidex/client/errors";
import { call } from "@aidex/client/rpc";
import { usePreferences } from "../../../app/providers/preferences";
import { useToast } from "../../../app/providers/toast";
import { modelTargetOf, parseModelKey } from "../../model-manager/catalog/modelKeys";
import { useProviderCatalog } from "../../model-manager/catalog/ProviderCatalog";
import { settingsConfiguration } from "../sessionConfig";
import type { SessionSettings } from "../sessionSettings";
import type { NewThread, SetupChanges, ThreadSetup } from "./useThreadSetup";

/**
 * Changes to what a thread works with. An open thread is saved with them at once and then shows what was
 * saved; a new one keeps them until its first message. One at a time: `isBusy` while one is on its way.
 */
export function useThreadChanges(setup: ThreadSetup, session: ChatSession | undefined) {
  const preferences = usePreferences();
  const catalog = useProviderCatalog();
  const notify = useToast();
  const [isBusy, setIsBusy] = useState(false);
  const [error, setError] = useState<string>();
  const { threadId, conversation } = setup;

  /** Runs an action of the thread, and says why it did not work. Whether it did. */
  const act = async (action: () => unknown): Promise<boolean> => {
    setIsBusy(true);
    setError(undefined);
    try {
      await action();
      return true;
    } catch (caught) {
      setError(toAidexError(caught).message);
      return false;
    } finally {
      setIsBusy(false);
    }
  };

  /** Saves the whole configuration of the open thread, and shows the thread as it is then. */
  const save = async (configuration: SessionConfig) => {
    if (!threadId) return;
    await call("agent.configuration.set", { session_id: threadId, configuration });
    await session?.load();
  };

  const change = (changes: SetupChanges, choice: NewThread): Promise<boolean> =>
    act(async () => {
      if (threadId) await save(setup.configuration(changes));
      else setup.choose(choice);
    });

  const changeMode = (mode: ConversationMode): Promise<boolean> =>
    act(async () => {
      // Checked for a new thread as well: Plan and Agent need a project.
      const configuration = setup.configuration({ mode });
      if (threadId) await save(configuration);
      else setup.choose({ mode });
    });

  const selectModel = async (key: string): Promise<void> => {
    const parsed = parseModelKey(key);
    if (!parsed) return;
    const { mode, permission, preferredPermission, runtimeId } = setup;
    const toRuntime = parsed.kind === "runtime" ? parsed.runtimeId : null;
    // Choosing the same runtime again repairs a mode it cannot run with.
    if (key === setup.resolved.key && !(toRuntime && mode !== "agent")) return;
    if (toRuntime && !setup.workspaceId) {
      setError("Choose a project first. An agent runtime works inside one.");
      return;
    }
    const descriptor = catalog.findModel(key);
    // What was allowed to one runtime is not allowed to the next one, or to AiDEX itself.
    const wanted = runtimeId !== null && runtimeId !== toRuntime ? preferredPermission : permission;
    const losesTools = !toRuntime && mode === "agent" && descriptor?.capabilities.tool_calls !== "native";
    const nextMode = toRuntime ? "agent" : losesTools ? "chat" : mode;
    const isChanged = await change(
      { mode: nextMode, target: modelTargetOf(parsed), permission: wanted },
      { mode: nextMode, permission: wanted === preferredPermission ? undefined : wanted, modelKey: key },
    );
    if (!isChanged) return;
    // The next new thread starts with it. An open one keeps its choice to itself.
    if (!threadId) preferences.setModelId(key);
    if (losesTools) {
      const name = catalog.models.find((model) => model.key === key)?.name ?? descriptor?.display_name ?? parsed.modelId;
      notify(`Switched to Chat: ${name} cannot use agent tools.`);
    }
  };

  return {
    isBusy,
    error,
    setError,
    act,
    save,
    changeMode,
    selectModel,
    changePermission: (permission: PermissionMode) => change({ permission }, { permission }),
    chooseProject: (workspaceId: string) => change({ workspaceId }, { workspaceId }),
    /** Throws, so that the dialog that asked can say why. */
    saveSettings: async (settings: SessionSettings) => {
      if (!conversation) throw new Error("The thread is still loading.");
      await save(settingsConfiguration(conversation, preferences.settings, settings));
    },
  };
}

export type ThreadChanges = ReturnType<typeof useThreadChanges>;
