import type { SessionDetail } from "../../dto/sessions";
import type { Space, SpaceSettings, SpaceSummary } from "../../dto/spaces";
import type { SpaceMember, SpacesMethods } from "../../methods/spaces";
import { find, refuse, type Handlers } from "../handlers";
import { summaryOf } from "./conversationMeta";
import { metaOf } from "./meta";
import { announce, isActive } from "./runs";
import { whileUnlocked, type DesktopState } from "./state";

/** What the daemon seals; what depends on the conversations is added to an answer. */
type SpaceRecord = Omit<Space, "conversations" | "delete_fingerprint">;

const invalid = (field: string, rule: string): never =>
  refuse("invalid_params", `${field}: ${rule}`, { reason: "invalid_space", field });

export function spacesHandlers(state: DesktopState): Handlers<SpacesMethods> {
  // Newest first, like the daemon's list.
  let spaces: SpaceRecord[] = [];
  let created = 0;

  const byId = (id: string) => find(spaces, (space) => space.id === id, "space");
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
    const given = Object.fromEntries(
      Object.entries(settings).filter(([, value]) => value !== undefined),
    ) as SpaceSettings;
    const { defaults, ...rest } = given;
    const next: SpaceRecord = { ...space, ...rest };
    if (defaults) {
      next.defaults = {
        provider_id: null,
        model_id: null,
        runtime_id: null,
        mode: null,
        ...defaults,
      };
    }
    next.name = next.name.trim();
    if (!next.name || next.name.length > 64) invalid("name", "one line of 1-64 characters");
    if (next.instructions.length > 8000) invalid("instructions", "at most 8000 characters");
    const taken = spaces.some(
      ({ id, name }) => id !== space.id && name.toLowerCase() === next.name.toLowerCase(),
    );
    if (taken) refuse("conflict", "another space has this name", { reason: "name_taken" });
    return next;
  };
  const save = (space: SpaceRecord): Space => {
    spaces = spaces.map((existing) => (existing.id === space.id ? space : existing));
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
    "space.list": () => ({ spaces: spaces.map(summary), unreadable: [] }),
    "space.get": ({ id }) => answer(byId(id)),
    "space.create": (settings) => {
      const now = Date.now();
      const blank: SpaceRecord = {
        id: `spc_NEW${created + 1}`,
        name: "",
        icon: "layers",
        color: "accent",
        instructions: "",
        defaults: { provider_id: null, model_id: null, runtime_id: null, mode: null },
        workspace_ids: [],
        memory_mode: "shared",
        revision: 1,
        created_at: now,
        updated_at: now,
      };
      const space = apply(blank, settings);
      created += 1;
      spaces = [space, ...spaces];
      return answer(space);
    },
    "space.update": ({ id, expected_revision, patch }) => {
      const space = byId(id);
      if (space.revision !== expected_revision) {
        refuse("conflict", "the space was changed since it was read", {
          reason: "space_changed",
          revision: space.revision,
        });
      }
      const next = apply(space, patch);
      if (JSON.stringify(next) === JSON.stringify(space)) return answer(space);
      return save({ ...next, revision: space.revision + 1, updated_at: Date.now() });
    },
    "space.archive": ({ id, archived = true }) => {
      const { archived_at, ...space } = byId(id);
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
      spaces = spaces.filter(({ id }) => id !== space.id);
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
