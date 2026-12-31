// Mirrors `aidex_native_sessions::{SpaceDetail, SpaceSummary, SpaceList, SpaceChange}`
// (crates/native-sessions/src/spaces/model.rs), served by the `space.*` methods
// (crates/aidexd/src/methods/spaces.rs). Sealed at rest and unavailable while the vault is locked.
// Hand-written until schema generation exists.
import type { ConversationMode } from "./sessions";

/** The name of a theme color, so a space follows the theme. */
export type SpaceColor =
  | "accent"
  | "chart-1"
  | "chart-2"
  | "chart-3"
  | "chart-4"
  | "chart-5"
  | "chart-6";

/** Whether the conversations of a space may use the user's own memory beside the space's. */
export type SpaceMemoryMode = "shared" | "isolated";

/** What a new conversation in the space starts from. It has no permission mode. */
export type SpaceDefaults = {
  /** Set together with `model_id`. */
  provider_id: string | null;
  model_id: string | null;
  runtime_id: string | null;
  mode: ConversationMode | null;
};

/** What a list shows of a space. */
export type SpaceSummary = {
  id: string;
  /** One line of 1-64 characters, unlike that of any other space. */
  name: string;
  /** An icon name of the interface; one saved by a newer app may be unknown here. */
  icon: string;
  /** One saved by a newer app may be unknown here. */
  color: SpaceColor | (string & {});
  /** Counts the changes of its settings, not archiving. */
  revision: number;
  /** Unix milliseconds. */
  created_at: number;
  updated_at: number;
  archived_at?: number;
  /** How many conversations are in it. */
  conversations: number;
};

export type Space = SpaceSummary & {
  /** At most 8000 characters. */
  instructions: string;
  defaults: SpaceDefaults;
  /** Links to projects. They give no access, and a project may be gone. */
  workspace_ids: string[];
  memory_mode: SpaceMemoryMode;
  /** Confirms that exactly the conversations now in the space are deleted with it. */
  delete_fingerprint: string;
};

export type SpaceList = {
  /** Newest first, archived ones included. */
  spaces: SpaceSummary[];
  /** Ids of spaces that are damaged or of a newer daemon. All that works is to delete them. */
  unreadable: string[];
};

/** `data.reason` of a refused `space.*` call. */
export type SpaceRefusal =
  /** A setting breaks its rule; `data.field` names it. */
  | "invalid_space"
  | "name_taken"
  | "too_many_spaces"
  /** There is a later revision than the one that was read. */
  | "space_changed"
  /** Other conversations would be deleted than the user confirmed. */
  | "confirmation_required"
  | "run_active"
  /** The space is one `space.list` names as `unreadable`. */
  | "unreadable";

/** Settings to change. Those left out stay as they are; `defaults` is replaced whole. */
export type SpaceSettings = {
  name?: string;
  icon?: string;
  color?: SpaceColor;
  instructions?: string;
  defaults?: Partial<SpaceDefaults>;
  workspace_ids?: string[];
  memory_mode?: SpaceMemoryMode;
};
