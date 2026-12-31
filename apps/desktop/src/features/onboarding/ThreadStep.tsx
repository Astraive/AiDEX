import { useRef, useState } from "react";
import { Composer, Notice } from "@aidex/ui/components";
import { Select, Stack } from "@aidex/ui/primitives";
import type { ConversationMode } from "@aidex/client/dto/sessions";
import { toAidexError } from "@aidex/client/errors";
import { usePreferences } from "../../app/providers/preferences";
import { useThreads } from "../../app/providers/threads";
import { ConversationModelPicker } from "../chat/ConversationModelPicker";
import { describeCurrentModel } from "../chat/currentModel";
import { resolveConversationModel } from "../chat/resolveConversationModel";
import { blockedReason } from "../home/readiness";
import { useReadiness } from "../home/useReadiness";
import { useProviderCatalog } from "../model-manager/catalog/ProviderCatalog";
import { parseModelKey } from "../model-manager/catalog/modelKeys";

/** The first message, with the model, project and mode it starts with. The thread page sends it. */
export function ThreadStep({ onStarted }: { onStarted: (page: "chat" | "agent") => void }) {
  const catalog = useProviderCatalog();
  const preferences = usePreferences();
  const { projects } = useThreads();
  const [draft, setDraft] = useState("");
  const [picked, setPicked] = useState<string>();
  const [chosenMode, setChosenMode] = useState<ConversationMode>();
  const [error, setError] = useState<string>();
  const textarea = useRef<HTMLTextAreaElement>(null);

  const available = projects.items?.filter(({ availability }) => availability.state === "available") ?? [];
  const projectId = picked ?? available.find(({ id }) => id === preferences.workspaceId)?.id ?? available[0]?.id ?? "";
  const resolved = resolveConversationModel({
    draftKey: null,
    preferenceKey: preferences.modelId,
    registryDefault: catalog.registryDefault,
    models: catalog.chatModels,
    inference: catalog.inference,
    runtimes: catalog.runtimes,
  });
  const ready = useReadiness(resolved);
  const external = parseModelKey(resolved.key)?.kind === "runtime";
  const tools = external || resolved.model?.capabilities.tool_calls === "native";
  // An external agent only runs as one, inside a project.
  const canAgent = !!projectId && tools;
  const mode: ConversationMode = external ? "agent" : (chosenMode ?? (canAgent ? "agent" : "chat"));
  // Setup ends with this thread, so it also waits for a check that is still running.
  const blocked =
    blockedReason(ready) ??
    (ready.kind === "loading"
      ? "Checking your models…"
      : resolved.state !== "ready"
        ? "Choose a model."
        : mode === "agent" && !canAgent
          ? "Choose a project to start an agent."
          : undefined);

  const start = async (text: string) => {
    setError(undefined);
    try {
      await preferences.updateSettings({ workspace_id: projectId });
    } catch (caught) {
      setError(toAidexError(caught).message);
      return;
    }
    preferences.setPendingPrompt(text.trim());
    preferences.setPendingWorkspaceId(projectId || null);
    onStarted(mode === "agent" ? "agent" : "chat");
  };

  return (
    <Stack gap={4}>
      <Stack direction="row" gap={3} wrap>
        <Select
          label="Project"
          value={projectId}
          options={[
            { value: "", label: "No project" },
            ...available.map(({ id, name }) => ({ value: id, label: name })),
          ]}
          onChange={(event) => setPicked(event.target.value)}
        />
        <Select
          label="Mode"
          value={mode}
          options={[
            { value: "chat", label: "Chat", disabled: external },
            { value: "agent", label: "Agent", disabled: !canAgent },
          ]}
          onChange={(event) => setChosenMode(event.target.value as ConversationMode)}
        />
      </Stack>
      <Composer
        textareaRef={textarea}
        label="Message"
        placeholder={mode === "chat" ? "Message AiDEX…" : "Describe the task…"}
        value={draft}
        onValueChange={setDraft}
        onSubmit={blocked ? undefined : (text) => void start(text)}
        submitBlockedReason={blocked}
        attachDisabledReason="Attach files once the thread has started"
        toolbarStart={
          <ConversationModelPicker
            value={resolved.key}
            current={describeCurrentModel(resolved, catalog)}
            onSelect={(key) => preferences.setModelId(key)}
          />
        }
      />
      {error ? (
        <Notice tone="danger" role="alert">
          {error}
        </Notice>
      ) : null}
    </Stack>
  );
}
