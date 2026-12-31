import type { SessionSummary } from "../dto/sessions";
import type { Space, SpaceList, SpaceSettings } from "../dto/spaces";

export type SpaceMember = { space_id: string; session_id: string };

/**
 * Spaces and which conversation is in which. `conversation.list {space_id}` lists the conversations
 * of one, and `conversation.create {space_id}` starts one there. A refusal names its `SpaceRefusal` in
 * `data.reason`.
 */
export type SpacesMethods = {
  "space.list": { params: undefined; result: SpaceList };
  "space.get": { params: { id: string }; result: Space };
  "space.create": { params: SpaceSettings & { name: string }; result: Space };
  /** `conflict` with `data.reason` `space_changed` when the space has a later revision. */
  "space.update": {
    params: { id: string; expected_revision: number; patch: SpaceSettings };
    result: Space;
  };
  /** `archived` is `true` unless it says otherwise. */
  "space.archive": { params: { id: string; archived?: boolean }; result: Space };
  /**
   * Conversations stay, in no space. To delete them too, ask the user and pass the
   * `delete_fingerprint` of the space as it was shown: `confirmation_required` tells that the
   * conversations in it are others by now.
   */
  "space.delete": {
    params:
      | { id: string; conversations?: "keep" }
      | { id: string; conversations: "delete"; fingerprint: string };
    result: { deleted: true; conversations_kept: number; conversations_deleted: number };
  };
  /** Moves a conversation that is in another space. Refused while it has an active run. */
  "space.add_conversation": { params: SpaceMember; result: SessionSummary };
  "space.remove_conversation": { params: SpaceMember; result: SessionSummary };
};
