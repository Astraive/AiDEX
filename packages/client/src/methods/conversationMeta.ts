import type { PageParams, SessionSummary } from "../dto/sessions";

/**
 * Params of `conversation.list`. A conversation must pass every filter given;
 * filters need an unlocked vault.
 */
export type ConversationListParams = PageParams & {
  archived?: boolean;
  /** Whether a snooze is still running. */
  snoozed?: boolean;
  settled?: boolean;
  unread?: boolean;
  workspace_id?: string;
  space_id?: string;
};

/** Applied once per `command_id` (1-128 bytes): sending it again changes nothing. */
export type ConversationCommand = { id: string; command_id: string };

export type ConversationSearchMatch = SessionSummary & {
  title_match: boolean;
  /** The first user or assistant message that holds the text. */
  message_index?: number;
  snippet?: string;
};
export type ConversationSearchPage = {
  matches: ConversationSearchMatch[];
  /** Present while conversations remain to look at, even when this page has no match. */
  next_cursor?: string;
  /** Nothing is searched while the vault is locked. */
  locked: boolean;
};

/** What a conversation list shows and filters by, and search. */
export type ConversationMetaMethods = {
  "conversation.rename": {
    params: ConversationCommand & { title: string };
    result: SessionSummary;
  };
  "conversation.pin": {
    params: ConversationCommand & { pinned: boolean };
    result: SessionSummary;
  };
  "conversation.archive": { params: ConversationCommand; result: SessionSummary };
  "conversation.unarchive": { params: ConversationCommand; result: SessionSummary };
  /** `until` is Unix milliseconds in the future, or `null` to wake the conversation. */
  "conversation.snooze": {
    params: ConversationCommand & { until: number | null };
    result: SessionSummary;
  };
  "conversation.settle": {
    params: ConversationCommand & { settled?: boolean };
    result: SessionSummary;
  };
  "conversation.mark_read": {
    params: ConversationCommand & { unread?: boolean };
    result: SessionSummary;
  };
  "conversation.search": {
    params: { query: string; cursor?: string; limit?: number; archived?: boolean };
    result: ConversationSearchPage;
  };
};
