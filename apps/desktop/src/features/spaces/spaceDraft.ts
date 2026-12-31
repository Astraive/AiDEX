// The settings of a space as the form holds them. Only what the user changed is saved, so a change made
// in another window meanwhile is kept.
import { RUNTIME_DEFAULT_MODEL } from "@aidex/client/dto/runtime";
import type { ConversationMode } from "@aidex/client/dto/sessions";
import type { Space, SpaceColor, SpaceDefaults, SpaceSettings } from "@aidex/client/dto/spaces";
import {
  isExternalRuntime,
  modelTargetOf,
  parseModelKey,
  runtimeModelKey,
  sessionModelKey,
} from "../model-manager/catalog/modelKeys";

export const NAME_LIMIT = 64;
export const INSTRUCTIONS_LIMIT = 8000;
export const PROJECT_LIMIT = 32;

export type SpaceDraft = {
  name: string;
  icon: string;
  color: string;
  instructions: string;
  /** Empty: what a new thread starts in anywhere else. */
  mode: ConversationMode | "";
  /** A key of the model picker; null for the app's default model. */
  modelKey: string | null;
  projects: readonly string[];
};

export const EMPTY_DRAFT: SpaceDraft = {
  name: "",
  icon: "layers",
  color: "accent",
  instructions: "",
  mode: "",
  modelKey: null,
  projects: [],
};

/** The model a new thread of the space starts with, as a key of the model picker. */
export function defaultModelKey({ provider_id, model_id, runtime_id }: SpaceDefaults): string | null {
  if (provider_id && model_id) return sessionModelKey({ provider_id, model_id, runtime_id });
  return isExternalRuntime(runtime_id) ? runtimeModelKey(runtime_id, RUNTIME_DEFAULT_MODEL) : null;
}

export const draftOf = (space: Space): SpaceDraft => ({
  name: space.name,
  icon: space.icon,
  color: space.color,
  instructions: space.instructions,
  mode: space.defaults.mode ?? "",
  modelKey: defaultModelKey(space.defaults),
  projects: space.workspace_ids,
});

const same = (a: SpaceDraft[keyof SpaceDraft], b: SpaceDraft[keyof SpaceDraft]) =>
  JSON.stringify(a) === JSON.stringify(b);

const changedKeys = (from: SpaceDraft, to: SpaceDraft) =>
  (Object.keys(to) as (keyof SpaceDraft)[]).filter((key) => !same(from[key], to[key]));

function defaultsOf({ mode, modelKey }: SpaceDraft): Partial<SpaceDefaults> {
  const model = parseModelKey(modelKey);
  return { mode: mode || null, ...(model ? modelTargetOf(model) : {}) };
}

/** The settings that differ between two drafts; with `EMPTY_DRAFT` first, those of a new space. */
export function changesBetween(from: SpaceDraft, to: SpaceDraft): SpaceSettings {
  const changed = new Set(changedKeys(from, to));
  return {
    ...(changed.has("name") && { name: to.name.trim() }),
    ...(changed.has("icon") && { icon: to.icon }),
    ...(changed.has("color") && { color: to.color as SpaceColor }),
    ...(changed.has("instructions") && { instructions: to.instructions }),
    // Replaced whole by the daemon, so both go together.
    ...((changed.has("mode") || changed.has("modelKey")) && { defaults: defaultsOf(to) }),
    ...(changed.has("projects") && { workspace_ids: [...to.projects] }),
  };
}

export const isChanged = (space: Space, draft: SpaceDraft): boolean => changedKeys(draftOf(space), draft).length > 0;

/** The draft on top of a later state of the space: what the user did not touch follows it. */
export function rebase(space: Space, draft: SpaceDraft, latest: Space): SpaceDraft {
  const mine = Object.fromEntries(changedKeys(draftOf(space), draft).map((key) => [key, draft[key]]));
  return { ...draftOf(latest), ...mine };
}

/** The form of a space's settings, and the state of the space it was filled from. */
export type SpaceForm = { base: Space; draft: SpaceDraft };

/**
 * What the form shows: what was typed into it before, or what is saved as long as nothing was, wherever that
 * was changed. Right after saving, `typed` is what was saved, until the space is read again.
 */
export const formOf = (space: Space, typed: SpaceForm | undefined): SpaceForm =>
  typed && (isChanged(typed.base, typed.draft) || typed.base.revision > space.revision)
    ? typed
    : { base: space, draft: draftOf(space) };

/** AiDEX Core counts a character outside the basic plane as one, and so must the form. */
export const lengthOf = (text: string): number => [...text].length;

/** What keeps the draft from being saved, by field. */
export function problemsOf({ name, instructions, projects }: SpaceDraft): Partial<Record<keyof SpaceDraft, string>> {
  return {
    ...(!name.trim() && { name: "Give the space a name." }),
    ...(lengthOf(name.trim()) > NAME_LIMIT && { name: `Use at most ${NAME_LIMIT} characters.` }),
    ...(lengthOf(instructions) > INSTRUCTIONS_LIMIT && {
      instructions: `Use at most ${INSTRUCTIONS_LIMIT.toLocaleString()} characters.`,
    }),
    ...(projects.length > PROJECT_LIMIT && { projects: `Link at most ${PROJECT_LIMIT} projects.` }),
  };
}
