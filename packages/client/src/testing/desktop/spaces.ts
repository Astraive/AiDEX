import type { SessionDetail } from "../../dto/sessions";
import type { Space, SpaceDefaults, SpaceSettings, SpaceSummary } from "../../dto/spaces";
import type { SpaceMember, SpacesMethods } from "../../methods/spaces";
import { find, refuse, type Handlers } from "../handlers";
import { summaryOf } from "./conversationMeta";
import { metaOf } from "./meta";
import { announce, isActive } from "./runs";
import { msAgo, whileUnlocked, type DesktopState, type SpaceRecord } from "./state";

// The rules of crates/native-sessions/src/spaces/model.rs. Only the settings a change has are checked.
const COLORS = ["accent", "chart-1", "chart-2", "chart-3", "chart-4", "chart-5", "chart-6"];
const NO_DEFAULTS: SpaceDefaults = {
  provider_id: null,
  model_id: null,
  runtime_id: null,
  mode: null,
};

const invalid = (field: string, rule: string): never =>
  refuse("invalid_params", `${field}: ${rule}`, { reason: "invalid_space", field });
/** As the daemon counts them: a character outside the basic plane is one. */
const charactersIn = (text: string): number => [...text].length;
const isId = (value: string): boolean => /^[\w.:-]{1,128}$/.test(value);

/** What does not even have the form of the params, which the daemon refuses before it reads the space. */
function requireForm(value: object, fields: readonly string[], what: string): void {
  const unknown = Object.keys(value).find((field) => !fields.includes(field));
  if (unknown !== undefined) refuse("invalid_params", `unknown field \`${unknown}\` in ${what}`);
}

const FIELDS = [
  "name",
  "icon",
  "color",
  "instructions",
  "defaults",
  "workspace_ids",
  "memory_mode",
] as const satisfies readonly (keyof SpaceSettings)[];

function requireSettings(settings: SpaceSettings): void {
  requireForm(settings, FIELDS, "the settings of a space");
  const { defaults, memory_mode } = settings;
  if (defaults) requireForm(defaults, Object.keys(NO_DEFAULTS), "the defaults of a space");
  if (defaults?.mode && !["chat", "plan", "agent"].includes(defaults.mode))
    refuse("invalid_params", `unknown mode \`${defaults.mode}\``);
  if (memory_mode && !["shared", "isolated"].includes(memory_mode))
    refuse("invalid_params", `unknown memory mode \`${memory_mode}\``);
}

/** The settings as they are saved, or the refusal of the first that breaks its rule. */
function checked(settings: SpaceSettings): Partial<SpaceRecord> {
  requireSettings(settings);
  const given = Object.entries(settings).filter(([, value]) => value != null);
  const next = Object.fromEntries(given) as Partial<SpaceRecord>;
  const { icon, color, instructions, workspace_ids } = next;
  if (next.name !== undefined) {
    next.name = next.name.trim();
    const length = charactersIn(next.name);
    if (!length || length > 64 || /\p{Cc}/u.test(next.name))
      invalid("name", "one line of 1-64 characters");
  }
  if (icon !== undefined && !/^[a-z0-9-]{1,32}$/.test(icon))
    invalid("icon", "1-32 lowercase letters, digits or `-`");
  if (color !== undefined && !COLORS.includes(color))
    invalid("color", `one of ${COLORS.join(", ")}`);
  if (instructions !== undefined && charactersIn(instructions) > 8000)
    invalid("instructions", "at most 8000 characters");
  if (next.defaults) {
    const defaults = { ...NO_DEFAULTS, ...next.defaults };
    const { provider_id, model_id, runtime_id } = defaults;
    if ((provider_id === null) !== (model_id === null))
      invalid("defaults", "provider_id and model_id are set together");
    if (provider_id !== null && !/^[a-z0-9][a-z0-9_-]{0,63}$/.test(provider_id))
      invalid("defaults", "invalid provider id");
    if (model_id !== null && !/^[\w.:/@+-]{1,256}$/.test(model_id))
      invalid("defaults", "invalid model id");
    if (runtime_id !== null && !isId(runtime_id)) invalid("defaults", "invalid runtime id");
    next.defaults = defaults;
  }
  if (workspace_ids) {
    const distinct = new Set(workspace_ids).size === workspace_ids.length;
    if (!distinct || workspace_ids.length > 32 || !workspace_ids.every(isId))
      invalid("workspace_ids", "at most 32 different project ids");
  }
  return next;
}

/** The spaces of the `live` drive: two with a thread, and one that was archived. */
export function liveSpaces(conversations: readonly SessionDetail[]): SpaceRecord[] {
  const seed = (
    id: string,
    name: string,
    daysAgo: number,
    session: string | undefined,
    settings: Partial<SpaceRecord>,
  ): SpaceRecord => {
    const inside = conversations.find((conversation) => conversation.id === session);
    if (inside) metaOf(inside).space_id = id;
    const created_at = msAgo(60 * 24 * daysAgo);
    return { ...blank(id, created_at), name, ...settings };
  };
  return [
    seed("spc_01RESEARCH", "Graph research", 6, "session_STORES", {
      icon: "flask",
      color: "chart-4",
      instructions: "Name the source of every number. Prefer papers to blog posts.",
      workspace_ids: ["wsp_01LATTICE", "wsp_01NOTES"],
    }),
    seed("spc_01LAUNCH", "Product launch", 12, "session_RELEASE", {
      icon: "sparkles",
      color: "chart-2",
      instructions:
        "Write for customers, not for engineers.\nUse short sentences and no jargon. The product is called AiDEX.",
      defaults: { ...NO_DEFAULTS, mode: "plan" },
      workspace_ids: ["wsp_01AIDEX"],
    }),
    seed("spc_01OFFSITE", "Team offsite", 40, undefined, {
      icon: "home",
      color: "chart-5",
      archived_at: msAgo(60 * 24 * 9),
    }),
  ];
}

const blank = (id: string, time: number): SpaceRecord => ({
  id,
  name: "",
  icon: "layers",
  color: "accent",
  instructions: "",
  defaults: NO_DEFAULTS,
  workspace_ids: [],
  memory_mode: "shared",
  revision: 1,
  created_at: time,
  updated_at: time,
});

export function spacesHandlers(state: DesktopState): Handlers<SpacesMethods> {
  let created = 0;

  const byId = (id: string) => find(state.spaces, (space) => space.id === id, "space");
  /** The space, unless its record does not open any more. */
  const readable = (id: string) => {
    if (state.spoiledSpaces.has(byId(id).id))
      refuse("conflict", "the space cannot be read", { reason: "unreadable" });
    return byId(id);
  };
  const changed = (space_id: string) =>
    state.events.emit({ type: "space.changed", data: { space_id } });
  const members = (id: string) =>
    state.conversations.filter((session) => metaOf(session).space_id === id);
  const answer = (space: SpaceRecord): Space => {
    const ids = members(space.id).map((session) => session.id);
    return {
      ...structuredClone(space),
      conversations: ids.length,
      delete_fingerprint: `fingerprint:${[space.id, ...ids.sort()].join(",")}`,
    };
  };
  const summary = (space: SpaceRecord): SpaceSummary => {
    const { instructions, defaults, workspace_ids, memory_mode, delete_fingerprint, ...shown } =
      answer(space);
    return shown;
  };
  const requireNoRun = (sessions: readonly SessionDetail[]) => {
    if (sessions.some(({ runs }) => runs.some(isActive))) {
      refuse("conflict", "cancel the active run of the conversation first", {
        reason: "run_active",
      });
    }
  };

  /** The space with these settings, or a refusal that leaves it as it was. */
  const apply = (space: SpaceRecord, settings: SpaceSettings): SpaceRecord => {
    const next = { ...space, ...checked(settings) };
    const taken = state.spaces.some(
      ({ id, name }) =>
        id !== space.id &&
        !state.spoiledSpaces.has(id) &&
        name.toLowerCase() === next.name.toLowerCase(),
    );
    if (taken) refuse("conflict", "another space has this name", { reason: "name_taken" });
    return next;
  };
  const save = (space: SpaceRecord): Space => {
    state.spaces = state.spaces.map((existing) => (existing.id === space.id ? space : existing));
    changed(space.id);
    return answer(space);
  };

  const change = (member: boolean) => (params: SpaceMember) => {
    const space = byId(params.space_id);
    const session = find(
      state.conversations,
      ({ id }) => id === params.session_id,
      "conversation",
    );
    const meta = metaOf(session);
    if ((meta.space_id === space.id) !== member) {
      requireNoRun([session]);
      if (member) meta.space_id = space.id;
      else delete meta.space_id;
    }
    announce(state, session);
    return summaryOf(session);
  };

  return whileUnlocked<Handlers<SpacesMethods>>(state, {
    "space.list": () => ({
      spaces: state.spaces.filter(({ id }) => !state.spoiledSpaces.has(id)).map(summary),
      unreadable: state.spaces.flatMap(({ id }) => (state.spoiledSpaces.has(id) ? [id] : [])),
    }),
    "space.get": ({ id }) => answer(readable(id)),
    "space.create": (settings) => {
      const space = apply(blank(`spc_NEW${created + 1}`, Date.now()), {
        ...settings,
        name: settings.name ?? "",
      });
      if (state.spaces.length >= 500)
        refuse("conflict", "a drive holds at most 500 spaces", { reason: "too_many_spaces" });
      created += 1;
      state.spaces = [space, ...state.spaces];
      changed(space.id);
      return answer(space);
    },
    "space.update": ({ id, expected_revision, patch }) => {
      requireSettings(patch);
      const space = readable(id);
      if (space.revision !== expected_revision) {
        refuse("conflict", "the space was changed since it was read", {
          reason: "space_changed",
          revision: space.revision,
        });
      }
      const next = apply(space, patch);
      if (JSON.stringify(next) === JSON.stringify(space)) return save(space);
      return save({ ...next, revision: space.revision + 1, updated_at: Date.now() });
    },
    "space.archive": ({ id, archived = true }) => {
      const { archived_at, ...space } = readable(id);
      return save(archived ? { ...space, archived_at: archived_at ?? Date.now() } : space);
    },
    "space.delete": (params) => {
      const space = byId(params.id);
      const sessions = members(space.id);
      requireNoRun(sessions);
      const gone = params.conversations === "delete" ? sessions : [];
      if (
        params.conversations === "delete" &&
        sessions.length &&
        params.fingerprint !== answer(space).delete_fingerprint
      ) {
        refuse("conflict", "deleting the conversations needs the current delete_fingerprint", {
          reason: "confirmation_required",
          conversations: sessions.length,
        });
      }
      for (const session of sessions) delete metaOf(session).space_id;
      state.conversations = state.conversations.filter((session) => !gone.includes(session));
      state.spaces = state.spaces.filter(({ id }) => id !== space.id);
      state.spoiledSpaces.delete(space.id);
      for (const session of gone) announce(state, session);
      changed(space.id);
      return {
        deleted: true,
        conversations_kept: sessions.length - gone.length,
        conversations_deleted: gone.length,
      };
    },
    "space.add_conversation": change(true),
    "space.remove_conversation": change(false),
  });
}
