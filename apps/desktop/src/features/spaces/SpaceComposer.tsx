import { useEffect, useRef, useSyncExternalStore, type RefObject } from "react";
import { Composer, Notice } from "@aidex/ui/components";
import { ChatIcon, ChevronDownIcon, FolderIcon } from "@aidex/ui/icons";
import {
  Button,
  Menu,
  MenuGroup,
  MenuGroupLabel,
  MenuPopup,
  MenuRadioGroup,
  MenuRadioItem,
  MenuTrigger,
  Stack,
  Text,
} from "@aidex/ui/primitives";
import type { ConversationMode } from "@aidex/client/dto/sessions";
import type { Space } from "@aidex/client/dto/spaces";
import { toAidexError } from "@aidex/client/errors";
import { call } from "@aidex/client/rpc";
import { useNavigation } from "../../app/providers/navigation";
import { usePreferences } from "../../app/providers/preferences";
import { useThreads } from "../../app/providers/threads";
import { useToast } from "../../app/providers/toast";
import { useFocusAfter } from "../../hooks/useFocusAfter";
import { useInferenceStatus } from "../../hooks/useInferenceStatus";
import { startsThread, type PageTab } from "../../lib/routes";
import type { Store } from "../../lib/store";
import { ConversationModelPicker } from "../chat/ConversationModelPicker";
import { PERMISSION_LABELS } from "../chat/continuation/permissions";
import { describeCurrentModel } from "../chat/currentModel";
import { resolveConversationModel } from "../chat/resolveConversationModel";
import { buildSessionConfig, configurationChanged, runtimePermission } from "../chat/sessionConfig";
import { useProviderCatalog } from "../model-manager/catalog/ProviderCatalog";
import { modelTargetOf, parseModelKey } from "../model-manager/catalog/modelKeys";
import { NOTHING_WRITTEN, threadToRetry, type PendingThread } from "./pendingThread";
import { defaultModelKey } from "./spaceDraft";
import { spaceProblem } from "./spaceText";

type Props = {
  space: Space;
  pending: Store<PendingThread>;
  /** The tab on screen now, also after this one was left. */
  shown: RefObject<PageTab<"space"> | undefined>;
  fieldRef: RefObject<HTMLTextAreaElement | null>;
};

const MODES: Record<ConversationMode, string> = { chat: "Chat", plan: "Plan", agent: "Agent" };
const NO_PROJECT = "none";

/** Starts a thread in the space, with the model, the mode and the projects of the space to start from. */
export function SpaceComposer({ space, pending, shown, fieldRef }: Props) {
  const { route, navigate } = useNavigation();
  const arriving = useRef(startsThread(route));
  const { threads, projects, refresh } = useThreads();
  const preferences = usePreferences();
  const catalog = useProviderCatalog();
  const inference = useInferenceStatus().data;
  const notify = useToast();
  const { text, picked, busy, error } = useSyncExternalStore(pending.subscribe, pending.get, pending.get);
  const change = (next: Partial<PendingThread>) => pending.set({ ...pending.get(), ...next });
  const pick = (next: PendingThread["picked"]) => change({ picked: { ...picked, ...next } });
  useEffect(() => {
    // Whoever came to start a thread arrived before the space was read, when there was no field to type in.
    const { activeElement } = document;
    const nothingChosen = activeElement === document.body || activeElement?.tagName === "H1";
    if (arriving.current && nothingChosen) fieldRef.current?.focus();
  }, [fieldRef]);
  // A message that was not sent is still there to go on with.
  useFocusAfter(busy, fieldRef);

  const resolved = resolveConversationModel({
    draftKey: picked.modelKey ?? defaultModelKey(space.defaults),
    preferenceKey: preferences.modelId,
    registryDefault: catalog.registryDefault,
    models: catalog.chatModels,
    inference,
    runtimes: catalog.runtimes,
  });
  const model = describeCurrentModel(resolved, catalog);
  const target = parseModelKey(resolved.key);
  // An agent program of its own works as an agent and in no other way.
  const runtimeId = target?.kind === "runtime" ? target.runtimeId : null;
  const mode = runtimeId ? "agent" : (picked.mode ?? space.defaults.mode ?? "chat");
  const permission = runtimeId
    ? runtimePermission(runtimeId, undefined, catalog.runtimes, catalog.runtimeDrivers)
    : (preferences.settings.permission_mode ?? "supervised");

  const available = (projects.items ?? []).filter(({ availability }) => availability.state === "available");
  const linked = available.filter(({ id }) => space.workspace_ids.includes(id));
  const others = available.filter((project) => !linked.includes(project));
  // A chat gets the files of a project only when the user says so; a plan and an agent work in one.
  const projectId = picked.projectId ?? (mode === "chat" ? undefined : linked[0]?.id);
  const project = available.find(({ id }) => id === projectId);

  const blocked = !preferences.loaded || (catalog.loading && resolved.state !== "ready")
    ? "Checking the models on this drive…"
    : resolved.state === "none"
      ? "Choose a model first."
      : resolved.state === "loading-local"
        ? `${model.name} is still loading. Send when it is ready.`
        : resolved.state !== "ready"
          ? `${model.name} is not available right now. Choose another model.`
          : mode !== "chat" && !project
            ? `Choose a project. ${mode === "plan" ? "A plan" : "An agent"} works in one.`
            : undefined;

  const submit = async () => {
    const content = text.trim();
    if (pending.get().busy || !content || blocked || !target) return;
    change({ busy: true, error: undefined });
    try {
      const config = buildSessionConfig({
        session: undefined,
        defaults: preferences.settings,
        title: content.slice(0, 72),
        mode,
        workspaceId: project?.id ?? "",
        isRegisteredWorkspace: (id) => id === project?.id,
        target: modelTargetOf(target),
        permission,
      });
      const before = await threadToRetry(pending.get(), content, space.id, threads.items);
      if (before && (configurationChanged(before.config, config) || before.config.title !== config.title)) {
        await call("agent.configuration.set", { session_id: before.id, configuration: config });
      }
      const { id } = before ?? (await call("conversation.create", { ...config, space_id: space.id }));
      const command_id = before?.text === content ? before.command_id : crypto.randomUUID();
      change({ tried: { id, config, text: content, command_id } });
      await call(mode === "agent" ? "agent.start" : "message.send", { session_id: id, content, command_id });
      pending.set(NOTHING_WRITTEN);
      refresh();
      if (shown.current === "threads") navigate({ page: mode === "agent" ? "agent" : "chat", id });
      else notify(`Message sent to “${config.title}”.`);
    } catch (caught) {
      const problem = spaceProblem(toAidexError(caught));
      change({ busy: false, error: problem });
      if (shown.current !== "threads") notify(`The message in ${space.name} was not sent: ${problem}`, "danger");
      refresh();
    }
  };

  return (
    <Stack gap={2}>
      {error ? (
        <Notice tone="danger" role="alert">
          The message was not sent: {error}
        </Notice>
      ) : null}
      <Composer
        size="compact"
        textareaRef={fieldRef}
        label={`New thread in ${space.name}`}
        placeholder={mode === "chat" ? `New thread in ${space.name}…` : "Describe the task…"}
        value={text}
        onValueChange={(next) => change({ text: next })}
        onSubmit={() => void submit()}
        submitBlockedReason={blocked}
        submitLabel="Start thread"
        disabled={busy}
        toolbarStart={
          <>
            <Menu>
              <MenuTrigger
                disabled={busy || runtimeId !== null}
                render={
                  <Button size="sm" variant="ghost" icon={<ChatIcon />} trailing={<ChevronDownIcon />} aria-label={`Mode: ${MODES[mode]}`}>
                    {MODES[mode]}
                  </Button>
                }
              />
              <MenuPopup align="start">
                <MenuRadioGroup value={mode} onValueChange={(next) => pick({ mode: next as ConversationMode })}>
                  {Object.entries(MODES).map(([value, label]) => (
                    <MenuRadioItem key={value} value={value} closeOnSelect>
                      {label}
                    </MenuRadioItem>
                  ))}
                </MenuRadioGroup>
              </MenuPopup>
            </Menu>
            <ConversationModelPicker
              value={resolved.key}
              current={model}
              onSelect={(modelKey) => pick({ modelKey })}
              disabled={busy}
            />
            <Menu>
              <MenuTrigger
                disabled={busy}
                render={
                  <Button
                    size="sm"
                    variant="ghost"
                    icon={<FolderIcon />}
                    trailing={<ChevronDownIcon />}
                    aria-label={project ? `Project: ${project.name}` : "No project"}
                  >
                    {project?.name ?? "No project"}
                  </Button>
                }
              />
              <MenuPopup align="start">
                <MenuRadioGroup
                  value={project?.id ?? NO_PROJECT}
                  onValueChange={(next) => pick({ projectId: next as string })}
                >
                  <MenuRadioItem value={NO_PROJECT} closeOnSelect>
                    No project
                  </MenuRadioItem>
                  {[
                    { label: "Linked to this space", list: linked },
                    { label: linked.length ? "Other projects" : "Projects", list: others },
                  ].map(({ label, list }) =>
                    list.length ? (
                      <MenuGroup key={label}>
                        <MenuGroupLabel>{label}</MenuGroupLabel>
                        {list.map(({ id, name }) => (
                          <MenuRadioItem key={id} value={id} closeOnSelect>
                            {name}
                          </MenuRadioItem>
                        ))}
                      </MenuGroup>
                    ) : null,
                  )}
                </MenuRadioGroup>
              </MenuPopup>
            </Menu>
          </>
        }
      />
      {mode === "chat" ? null : (
        <Text variant="label" tone="muted">
          Permission: {PERMISSION_LABELS[permission]}. You can change it in the thread.
        </Text>
      )}
    </Stack>
  );
}
