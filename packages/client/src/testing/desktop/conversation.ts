import type {
  ConversationForkParams,
  SessionConfig,
  SessionDetail,
  SessionSummary,
} from "../../dto/sessions";
import type { ConversationMethods } from "../../methods/conversation";
import { find, pageOf, refuse, type Handlers } from "../handlers";
import { conversation } from "./nativeView";
import { metaOf, passes, summaryOf } from "./conversationMeta";
import { sandbox } from "./drive";
import { announce, requireIdle } from "./runs";
import { requireVault, whileUnlocked, type DesktopState } from "./state";

/** Everything about conversations but sending and running, which is in `chat.ts`. */
export function conversationHandlers(state: DesktopState): Handlers<ConversationMethods> {
  let created = 0;
  const byId = (id: string) =>
    find(state.conversations, (session) => session.id === id, "conversation");

  // A locked drive still lists its conversations, without anything that says what they are.
  const summary = (session: SessionDetail): SessionSummary =>
    state.vault === "unlocked"
      ? summaryOf(session)
      : { id: session.id, status: session.runs.at(-1)?.status ?? "idle", locked: true };

  const create = (config: SessionConfig, messages: SessionDetail["messages"] = []) => {
    const session = conversation(`session_NEW${++created}`, config, Date.now(), { messages });
    state.conversations = [session, ...state.conversations];
    announce(state, session);
    return session;
  };
  const fork = ({ source_id, configuration, title }: ConversationForkParams) => {
    const source = byId(source_id);
    const copy = create({ ...configuration, title: title ?? configuration.title }, source.messages);
    copy.forked_from = { session_id: source.id, message_count: source.messages.length };
    const { space_id } = metaOf(source);
    if (space_id) metaOf(copy).space_id = space_id;
    return copy;
  };

  return {
    "conversation.list": (params) => {
      const { offset, limit, ...filter } = params ?? {};
      const filtered = Object.values(filter).some((value) => value !== undefined);
      if (filtered) requireVault(state);
      const listed = state.conversations
        .map(summary)
        .filter((entry) => !filtered || passes(entry, filter));
      const { items, total, page } = pageOf(listed, { offset, limit });
      return { sessions: items, total_sessions: total, ...page };
    },
    "execution.status": () => {
      const runs = state.conversations
        .flatMap((session) => session.runs)
        .map(({ id, session_id, status }) => ({ id, session_id, status }));
      return {
        capabilities: {
          sandbox,
          automatic_reviewer: false,
          auto_falls_back_to: "supervised",
          shell_requires_full_access_on_windows: true,
          filesystem_confinement: false,
          network_confinement: false,
          max_children: 4,
          max_child_depth: 2,
          max_steps: 128,
          configured_fallback: true,
        },
        total_sessions: state.conversations.length,
        sessions: state.conversations.map(summary),
        total_runs: runs.length,
        runs,
        runtime_descriptors: [],
      };
    },
    ...whileUnlocked<Handlers<ConversationMethods>>(state, {
      "run.tool_output": ({ run_id, call_id, message_index, offset = 0 }) => {
        const session = find(
          state.conversations,
          ({ runs }) => runs.some(({ id }) => id === run_id),
          "run",
        );
        const results = session.messages.filter(
          (message, index) =>
            message.tool_call_id === call_id && (message_index ?? index) === index,
        );
        if (results.length > 1) {
          refuse("conflict", "several results have this call id: pass the message_index of one");
        }
        const stored = find(results, () => true, "tool result");
        const total_bytes = new TextEncoder().encode(stored.content).length;
        return {
          content: offset === 0 ? stored.content : "",
          digest: "0".repeat(64),
          exists: true,
          next_offset: null,
          offset,
          total_bytes,
          truncated: false,
          complete: true,
        };
      },
      "conversation.get": ({ id }) => byId(id),
      "conversation.create": (config) => create(config),
      "conversation.fork": fork,
      "conversation.pin": ({ id, pinned }) => {
        const session = byId(id);
        session.pinned = pinned;
        announce(state, session);
        return summary(session);
      },
      "conversation.delete": ({ id }) => {
        const session = byId(id);
        requireIdle(session, "deleting session");
        state.conversations = state.conversations.filter((existing) => existing !== session);
        announce(state, session);
        return { deleted: true };
      },
      "agent.configuration.set": ({ session_id, configuration }) => {
        const session = byId(session_id);
        requireIdle(session, "changing configuration");
        Object.assign(session, configuration);
        announce(state, session);
        return configuration;
      },
      "history.list": ({ session_id, run_id, ...params }) => {
        const session = session_id
          ? byId(session_id)
          : find(state.conversations, ({ runs }) => runs.some(({ id }) => id === run_id), "run");
        const { items, total, page } = pageOf(session.messages, params);
        return { messages: items, total_messages: total, ...page };
      },
    }),
  };
}

/** `requireVault` for lists a locked vault refuses only when there is something to read. */
export function requireReadable(state: DesktopState): void {
  if (state.conversations.length) requireVault(state);
}
