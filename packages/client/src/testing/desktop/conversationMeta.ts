import type { SessionDetail, SessionSummary } from "../../dto/sessions";
import type {
  ConversationListParams,
  ConversationMetaMethods,
} from "../../methods/conversationMeta";
import { find, refuse, type Handlers } from "../handlers";
import { announce } from "./runs";
import { whileUnlocked, type DesktopState } from "./state";

/** What the daemon keeps beside a conversation, and the commands it has applied. */
type Meta = {
  updated_at?: number;
  archived_at?: number;
  snoozed_until?: number;
  settled_at?: number;
  unread?: boolean;
  space_id?: string;
  commands: Map<string, string>;
};

const metas = new WeakMap<SessionDetail, Meta>();

export function metaOf(session: SessionDetail): Meta {
  const meta = metas.get(session) ?? { commands: new Map<string, string>() };
  metas.set(session, meta);
  return meta;
}

/** The list entry of a conversation in an unlocked vault. */
export function summaryOf(session: SessionDetail): SessionSummary {
  const { commands: _, updated_at, unread, ...kept } = metaOf(session);
  return {
    id: session.id,
    status: session.runs.at(-1)?.status ?? "idle",
    locked: false,
    title: session.title,
    pinned: session.pinned,
    workspace_id: session.workspace_id,
    mode: session.mode,
    provider_id: session.provider_id,
    model_id: session.model_id,
    created_at: session.created_at,
    updated_at: updated_at ?? session.runs.at(-1)?.updated_at ?? session.created_at,
    unread: unread ?? false,
    ...kept,
  };
}

/** Whether a list entry passes every filter given. */
export function passes(summary: SessionSummary, filter: ConversationListParams): boolean {
  const is = (wanted: boolean | undefined, value: boolean) =>
    wanted === undefined || wanted === value;
  return (
    is(filter.archived, summary.archived_at !== undefined) &&
    is(filter.snoozed, (summary.snoozed_until ?? 0) > Date.now()) &&
    is(filter.settled, summary.settled_at !== undefined) &&
    is(filter.unread, summary.unread === true) &&
    (filter.workspace_id === undefined || summary.workspace_id === filter.workspace_id) &&
    (filter.space_id === undefined || summary.space_id === filter.space_id)
  );
}

export function conversationMetaHandlers(state: DesktopState): Handlers<ConversationMetaMethods> {
  const byId = (id: string) =>
    find(state.conversations, (session) => session.id === id, "conversation");

  const change = <P extends { id: string; command_id: string }>(
    apply: (params: P, meta: Meta, session: SessionDetail) => void,
    method: string,
  ) => {
    return (params: P): SessionSummary => {
      const session = byId(params.id);
      const meta = metaOf(session);
      const { command_id, ...arguments_ } = params;
      const fingerprint = `${method} ${JSON.stringify(arguments_)}`;
      const applied = meta.commands.get(command_id);
      if (applied === undefined) {
        apply(params, meta, session);
        meta.commands.set(command_id, fingerprint);
      } else if (applied !== fingerprint) {
        refuse("conflict", "command id reused with different arguments");
      }
      announce(state, session);
      return summaryOf(session);
    };
  };

  const search: Handlers<ConversationMetaMethods>["conversation.search"] = (params) => {
    // A locked drive is searched too, and finds nothing.
    if (state.vault !== "unlocked") return { matches: [], locked: true };
    const needle = params.query.trim().toLowerCase();
    if (!needle) refuse("invalid_params", "a search is 1-256 characters");
    const found = state.conversations.flatMap((session) => {
      const summary = summaryOf(session);
      const message = session.messages.find(
        ({ role, content }) =>
          (role === "user" || role === "assistant") && content.toLowerCase().includes(needle),
      );
      const title_match = session.title.toLowerCase().includes(needle);
      const wanted =
        params.archived === undefined || params.archived === (summary.archived_at !== undefined);
      if (!wanted || (!title_match && !message)) return [];
      const text = message && {
        message_index: message.original_index,
        snippet: message.content.slice(0, 160),
      };
      return [{ ...summary, title_match, ...text }];
    });
    const from = params.cursor ? found.findIndex(({ id }) => id === params.cursor) + 1 : 0;
    const matches = found.slice(from, from + (params.limit ?? 20));
    const more = from + matches.length < found.length;
    return { matches, locked: false, ...(more ? { next_cursor: matches.at(-1)?.id } : {}) };
  };

  const changes = whileUnlocked<Handlers<ConversationMetaMethods>>(state, {
    "conversation.rename": change(({ title }, meta, session) => {
      const name = title.trim();
      if (!name) refuse("invalid_params", "a title is one line of 1-512 bytes");
      session.title = name;
      meta.updated_at = Date.now();
    }, "rename"),
    "conversation.archive": change((_, meta) => {
      meta.archived_at ??= Date.now();
    }, "archive"),
    "conversation.unarchive": change((_, meta) => {
      delete meta.archived_at;
    }, "unarchive"),
    "conversation.snooze": change(({ until }, meta) => {
      if (until === null) delete meta.snoozed_until;
      else if (until <= Date.now()) refuse("invalid_params", "a snooze must end in the future");
      else {
        meta.snoozed_until = until;
        delete meta.settled_at;
      }
    }, "snooze"),
    "conversation.settle": change(({ settled = true }, meta) => {
      if (!settled) {
        delete meta.settled_at;
        return;
      }
      meta.settled_at ??= Date.now();
      delete meta.snoozed_until;
      meta.unread = false;
    }, "settle"),
    "conversation.mark_read": change(({ unread = false }, meta) => {
      meta.unread = unread;
    }, "mark_read"),
  });
  return { ...changes, "conversation.search": search };
}
