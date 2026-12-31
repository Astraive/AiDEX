import { useRef, useSyncExternalStore, type FormEvent, type RefObject } from "react";
import { flushSync } from "react-dom";
import { DangerAction, DangerZone, Notice, SettingRow, SettingsSection } from "@aidex/ui/components";
import { Button, CheckboxGroup, Select, Stack, Text } from "@aidex/ui/primitives";
import type { Space } from "@aidex/client/dto/spaces";
import { toAidexError } from "@aidex/client/errors";
import { call } from "@aidex/client/rpc";
import { useThreads } from "../../app/providers/threads";
import { useToast } from "../../app/providers/toast";
import { useFocusAfter } from "../../hooks/useFocusAfter";
import { useInferenceStatus } from "../../hooks/useInferenceStatus";
import type { PageTab } from "../../lib/routes";
import type { Store } from "../../lib/store";
import { ConversationModelPicker } from "../chat/ConversationModelPicker";
import { describeCurrentModel } from "../chat/currentModel";
import { resolveConversationModel } from "../chat/resolveConversationModel";
import { useProviderCatalog } from "../model-manager/catalog/ProviderCatalog";
import {
  changesBetween,
  draftOf,
  formOf,
  isChanged,
  problemsOf,
  rebase,
  type SpaceDraft,
  type SpaceForm,
} from "./spaceDraft";
import { SpaceIdentityFields, SpaceInstructionsField } from "./SpaceFields";
import { refusalOf, spaceProblem } from "./spaceText";
import type { SpaceActions } from "./useSpaceActions";

/** What the user typed into the settings, and how saving it goes. */
export type SettingsEdit = {
  form?: SpaceForm;
  busy: boolean;
  failure?: { message: string; field?: "name" };
};

type Props = {
  /** As it was read last; it may have changed in another window since the form was filled. */
  space: Space;
  edit: Store<SettingsEdit>;
  /** The tab on screen now, also after this one was left. */
  shown: RefObject<PageTab<"space"> | undefined>;
  onSaved: () => void;
  actions: SpaceActions;
  onDelete: () => void;
};

/** What all threads of the space share, and what becomes of the space itself. */
export function SpaceSettings({ space, edit, shown, onSaved, actions, onDelete }: Props) {
  const { projects, refresh } = useThreads();
  const notify = useToast();
  const { form, busy, failure } = useSyncExternalStore(edit.subscribe, edit.get, edit.get);
  const update = (next: Partial<SettingsEdit>) => edit.set({ ...edit.get(), ...next });
  const { base, draft } = formOf(space, form);
  const changed = isChanged(base, draft);
  // Right after saving it is the other way round, until the space is read again.
  const behind = space.revision > base.revision;
  const asks = behind && changed && !busy;

  const fill = (next: SpaceForm) => update({ form: next, failure: undefined });
  const change = (next: Partial<SpaceDraft>) => {
    const now = formOf(space, edit.get().form);
    fill({ base: now.base, draft: { ...now.draft, ...next } });
  };
  const problems = problemsOf(draft);
  // The fields are disabled while saving, also the name if that is where the user pressed Enter.
  const nameRef = useRef<HTMLInputElement>(null);
  useFocusAfter(busy, nameRef);
  const saveRef = useRef<HTMLButtonElement>(null);
  const keepRef = useRef<HTMLButtonElement>(null);
  // Either answer takes the question about the other window away, and its buttons with it.
  const answer = (next: SpaceDraft) => {
    fill({ base: space, draft: next });
    saveRef.current?.focus();
  };

  const save = async (event: FormEvent) => {
    event.preventDefault();
    if (edit.get().busy || !changed || Object.keys(problems).length) return;
    // The question comes first, and from the name field it is out of view.
    if (asks) return keepRef.current?.focus();
    update({ busy: true, failure: undefined });
    try {
      const saved = await call("space.update", {
        id: base.id,
        expected_revision: base.revision,
        patch: changesBetween(draftOf(base), draft),
      });
      update({ busy: false, form: { base: saved, draft: draftOf(saved) } });
      notify("Space saved");
      onSaved();
    } catch (caught) {
      const error = toAidexError(caught);
      const refusal = refusalOf(error);
      const nameTaken = refusal === "name_taken";
      flushSync(() =>
        update({
          busy: false,
          failure: { message: spaceProblem(error), ...(nameTaken && { field: "name" as const }) },
        }),
      );
      // It says why at the name or above the button, and either may be out of view.
      if (nameTaken) nameRef.current?.focus();
      else saveRef.current?.scrollIntoView({ block: "nearest" });
      // Once the later state is read, the question about it takes the place of the failure.
      if (refusal === "space_changed") onSaved();
      if (shown.current !== "settings") notify(`${base.name} was not saved: ${spaceProblem(error)}`, "danger");
    } finally {
      refresh();
    }
  };

  const gone = draft.projects.filter((id) => projects.items && !projects.items.some((project) => project.id === id));
  return (
    <Stack gap={5}>
      <form onSubmit={(event) => void save(event)} noValidate aria-label="Space settings">
        <Stack gap={5}>
          <SettingsSection title="Name and look" titleLevel={2}>
            <SpaceIdentityFields
              draft={draft}
              onChange={change}
              error={failure?.field === "name" ? failure.message : problems.name}
              disabled={busy}
              nameRef={nameRef}
            />
          </SettingsSection>
          <SettingsSection title="Shared with every thread" titleLevel={2}>
            <SpaceInstructionsField draft={draft} onChange={change} error={problems.instructions} disabled={busy} />
          </SettingsSection>
          <SettingsSection
            title="New threads start with"
            titleLevel={2}
            description="You can still choose otherwise for each thread. Permissions are not part of a space."
          >
            <SettingRow
              title="Mode"
              control={
                <Select
                  label="Mode"
                  labelVisibility="hidden"
                  value={draft.mode}
                  disabled={busy}
                  options={[
                    { value: "", label: "App default (Chat)" },
                    { value: "chat", label: "Chat" },
                    { value: "plan", label: "Plan" },
                    { value: "agent", label: "Agent" },
                  ]}
                  onValueChange={(mode) => change({ mode: mode as SpaceDraft["mode"] })}
                />
              }
            />
            <SettingRow
              title="Model"
              control={<DefaultModel draft={draft} onChange={change} disabled={busy} />}
              {...(draft.modelKey && {
                reset: { label: "Use the app's default model", onReset: () => change({ modelKey: null }) },
              })}
            />
          </SettingsSection>
          <SettingsSection
            title="Linked projects"
            titleLevel={2}
            description="Offered first when you start a thread here. A link gives the space no access to the files of a project."
          >
            {projects.items?.length || gone.length ? (
              <CheckboxGroup
                label="Linked projects"
                labelVisibility="hidden"
                value={draft.projects}
                onValueChange={(next) => change({ projects: next })}
                options={[
                  ...(projects.items ?? []).map(({ id, name, path, availability }) => ({
                    value: id,
                    title: name,
                    description: path,
                    meta: availability.state === "available" ? undefined : "Unavailable",
                    disabled: busy,
                  })),
                  ...gone.map((id) => ({ value: id, title: "Removed project", disabled: busy })),
                ]}
              />
            ) : (
              <Text tone="muted">{projects.error ? "The projects could not be read." : "There are no projects yet."}</Text>
            )}
            {problems.projects ? <Notice tone="danger">{problems.projects}</Notice> : null}
          </SettingsSection>
          {asks ? (
            <Notice tone="warning" variant="banner" role="alert">
              <Stack gap={3} align="start">
                <Text as="span">The space was changed in another window. Your changes here are not saved yet.</Text>
                <Stack direction="row" gap={2} wrap>
                  <Button ref={keepRef} size="sm" onClick={() => answer(rebase(base, draft, space))}>
                    Keep my changes
                  </Button>
                  <Button size="sm" variant="ghost" onClick={() => answer(draftOf(space))}>
                    Discard them
                  </Button>
                </Stack>
              </Stack>
            </Notice>
          ) : failure && !failure.field ? (
            <Notice tone="danger" role="alert">
              {failure.message}
            </Notice>
          ) : null}
          <Stack direction="row" gap={2} justify="end">
            <Button
              variant="ghost"
              disabled={!changed || busy}
              focusableWhenDisabled
              onClick={() => fill({ base: space, draft: draftOf(space) })}
            >
              Discard changes
            </Button>
            <Button
              ref={saveRef}
              type="submit"
              variant="primary"
              disabled={!changed || busy || Object.keys(problems).length > 0}
              focusableWhenDisabled
            >
              {busy ? "Saving…" : "Save changes"}
            </Button>
          </Stack>
        </Stack>
      </form>
      <DangerZone title="Archive or delete" titleLevel={2}>
        <SettingRow
          title={space.archived_at === undefined ? "Archive this space" : "This space is archived"}
          description={
            space.archived_at === undefined
              ? "It leaves the sidebar, and its threads are listed under Projects and Chats. You can restore it from All spaces."
              : "Restored, it is back in the sidebar with its threads."
          }
          control={
            <Button onClick={() => (space.archived_at === undefined ? actions.archive(space) : actions.restore(space))}>
              {space.archived_at === undefined ? "Archive space" : "Restore space"}
            </Button>
          }
        />
        <DangerAction
          title="Delete this space"
          description="Its instructions and settings are deleted for good. You choose whether its threads are kept; projects and their files always are."
          actionLabel="Delete space…"
          onAction={onDelete}
        />
      </DangerZone>
    </Stack>
  );
}

type DefaultModelProps = {
  draft: SpaceDraft;
  onChange: (change: Partial<SpaceDraft>) => void;
  disabled: boolean;
};

function DefaultModel({ draft, onChange, disabled }: DefaultModelProps) {
  const catalog = useProviderCatalog();
  const inference = useInferenceStatus().data;
  const resolved = resolveConversationModel({
    draftKey: draft.modelKey,
    preferenceKey: "",
    registryDefault: null,
    models: draft.modelKey ? catalog.chatModels : [],
    inference,
    runtimes: catalog.runtimes,
  });
  return (
    <>
      {draft.modelKey ? null : (
        <Text as="span" tone="muted">
          App default
        </Text>
      )}
      <ConversationModelPicker
        value={resolved.key}
        current={describeCurrentModel(resolved, catalog)}
        onSelect={(modelKey) => onChange({ modelKey })}
        disabled={disabled}
      />
    </>
  );
}
