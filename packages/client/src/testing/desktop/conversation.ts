import type {
  ConversationForkParams,
  HistoryScope,
  Message,
  SessionConfig,
  SessionDetail,
  SessionSummary,
} from "../../dto/sessions";
import type { ConversationMethods } from "../../methods/conversation";
import { find, pageOf, refuse, type Handlers } from "../handlers";
import { passes, summaryOf } from "./conversationMeta";
import { metaOf } from "./meta";
import { bytesOf, chunk, conversation, sessionView, wholeText } from "./nativeView";
import { sandbox } from "./drive";
import { announce, requireIdle } from "./runs";
import { requireVault, whileUnlocked, type DesktopState } from "./state";

/**
 * The history a fork starts with (crates/native-sessions/src/fork.rs): calls without a result and
 * empty answers at the end are left out, and every message keeps its index.
 */
function forkMessages(source: readonly Message[]): Message[] {
  const answered = new Set(source.map(({ tool_call_id }) => tool_call_id));
  const messages = source.map((message) => {
    const tool_calls = message.tool_calls.filter(({ id }) => answered.has(id));
    const left_out = message.tool_calls.length - tool_calls.length;
    return { ...message, tool_calls, tool_calls_total: message.tool_calls_total - left_out };
  });
  const isEmpty = ({ role, content, tool_calls }: Message) =>
    role === "assistant" && !content.trim() && !tool_calls.length;
  while (messages.length && isEmpty(messages[messages.length - 1])) messages.pop();
  return messages;
}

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

  const create = (
    config: SessionConfig,
    messages: SessionDetail["messages"] = [],
    space_id?: string,
  ) => {
    const session = conversation(`session_NEW${++created}`, config, Date.now(), { messages });
    if (space_id !== undefined) metaOf(session).space_id = space_id;
    state.conversations = [session, ...state.conversations];
    announce(state, session);
    return session;
  };
  /** The conversation each fork command made: sending one again answers with that conversation. */
  const forks = new Map<string, { request: string; id: string }>();
  const fork = ({ source_id, configuration, title, command_id }: ConversationForkParams) => {
    if (command_id !== undefined && (!command_id || bytesOf(command_id) > 128))
      refuse("invalid_params", "command_id must be 1-128 bytes");
    const named = (title ?? configuration.title).trim()
      ? (title ?? configuration.title)
      : "New conversation";
    const config = { ...configuration, title: named };
    const source = byId(source_id);
    const command = command_id === undefined ? undefined : `${source_id} ${command_id}`;
    const request = JSON.stringify(config);
    const forked = command === undefined ? undefined : forks.get(command);
    if (forked)
      return forked.request === request
        ? byId(forked.id)
        : refuse("conflict", "command id reused with different arguments");
    requireIdle(source, "forking the conversation");

    const messages = forkMessages(source.messages);
    const copy = create(config, messages, metaOf(source).space_id);
    copy.forked_from = { session_id: source.id, message_count: messages.length };
    if (command !== undefined) forks.set(command, { request, id: copy.id });
    return copy;
  };

  /** The conversation that `history.list` or `history.read` is about. */
  const scoped = ({ session_id, run_id }: HistoryScope) =>
    session_id
      ? byId(session_id)
      : find(state.conversations, ({ runs }) => runs.some(({ id }) => id === run_id), "run");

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
      "conversation.get": ({ id, message_offset, message_limit }) =>
        sessionView(byId(id), message_limit, message_offset),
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
        const text = wholeText(stored);
        return {
          content: offset === 0 ? text : "",
          digest: "0".repeat(64),
          exists: true,
          next_offset: null,
          offset,
          total_bytes: bytesOf(text),
          truncated: false,
          complete: true,
        };
      },
      "conversation.create": ({ space_id, ...config }) => {
        if (space_id === undefined) return create(config);
        find(state.spaces, ({ id }) => id === space_id, "space");
        return create(config, [], space_id);
      },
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
      "history.list": ({ session_id, run_id, limit = 100, ...params }) => {
        const { messages } = scoped({ session_id, run_id });
        const { items, total, page } = pageOf(messages, { ...params, limit });
        return { messages: items, total_messages: total, ...page };
      },
      "history.read": ({ index, field = "content", call_index = 0, offset, limit, ...scope }) => {
        const saved = scoped(scope).messages[index];
        if (!saved) return refuse("invalid_params", "message index exceeds history");
        if (field === "content") return chunk(wholeText(saved), { offset, limit });
        const called = saved.tool_calls[call_index];
        if (!called) return refuse("invalid_params", "tool call index exceeds message");
        return chunk(field === "tool_arguments" ? called.arguments : "", { offset, limit });
      },
    }),
  };
}

/** `requireVault` for lists a locked vault refuses only when there is something to read. */
export function requireReadable(state: DesktopState): void {
  if (state.conversations.length) requireVault(state);
}
