// Chats over the mock desktop host for unit tests, which reach it the way the bridge does. Nothing
// in the mock happens by itself, so what a test sees a chat do is all that it does.
import assert from "node:assert/strict";
import type { EventEnvelope, EventKind } from "../dto/daemon";
import type {
  RpcMethod,
  RpcParams,
  RpcResult,
  SubscribeHandlers,
  Subscription,
  SubscriptionEnded,
} from "../rpc";
import { toAidexError } from "../errors";
import { commandCall } from "../testing/desktop/approvalRecords";
import { createDesktopHost } from "../testing/desktop/host";
import type { DesktopScenario } from "../testing/desktop/options";
import type { ChatDaemon } from "./daemon";
import type { AidexMessage, AidexPart } from "./messages";
import { createChatRegistry } from "./registry";
import type { ChatSession } from "./session";

/** Everything that changes what the daemon does. Reading and following a conversation do not. */
const ACTS = /^(message\.send|agent\.start|run\.(cancel|resume)|approval\.respond)$/;

type Notification = { subscription: string; method: string; data: unknown };

export function openDaemon(scenario: DesktopScenario = "live") {
  const handlers = new Map<string, SubscribeHandlers>();
  // The daemon sends what was missed, or ends the stream, before the page knows its subscription.
  let early: Notification[] = [];
  const earlyEnds = new Map<string, SubscriptionEnded>();
  const host = createDesktopHost(
    { scenario },
    {
      notification: (event) => {
        const known = handlers.get(event.subscription);
        if (known) known.onData(event.data, event.method);
        else early.push(event);
      },
      ended: (event) => {
        const known = handlers.get(event.subscription);
        if (!known) return void earlyEnds.set(event.subscription, event);
        handlers.delete(event.subscription);
        known.onEnd?.(event);
      },
    },
  );
  const asked: { method: string; params: unknown }[] = [];
  const invoke = async <T>(command: string, args: Record<string, unknown>): Promise<T> => {
    try {
      return (await host.invoke(command, args)) as T;
    } catch (error) {
      throw toAidexError(error);
    }
  };
  const daemon: ChatDaemon = {
    call: <M extends RpcMethod>(method: M, params?: RpcParams<M>) => {
      asked.push({ method, params });
      return invoke<RpcResult<M>>("rpc_call", { method, params: params ?? null });
    },
    subscribe: async (method, params, given): Promise<Subscription> => {
      const { subscription, initial } = await invoke<{ subscription: string; initial: unknown }>(
        "rpc_subscribe",
        { method, params },
      );
      handlers.set(subscription, given);
      const missed = early.filter((event) => event.subscription === subscription);
      early = early.filter((event) => event.subscription !== subscription);
      for (const { data, method: kind } of missed) given.onData(data, kind);
      const ended = earlyEnds.get(subscription);
      if (ended && handlers.delete(subscription)) given.onEnd?.(ended);
      return {
        id: subscription,
        initial,
        unsubscribe: async () => {
          if (!handlers.delete(subscription)) return;
          await invoke("rpc_unsubscribe", { subscription });
        },
      };
    },
  };
  return {
    host,
    daemon,
    script: host.chat,
    /** What was asked of the daemon that changes something, with its params. */
    acts: () => asked.filter(({ method }) => ACTS.test(method)),
    asked,
    /** Send an event about a conversation, as the daemon does. */
    emit: (session_id: string, event: EventKind): EventEnvelope => host.emit(event, { session_id }),
    openStreams: () => handlers.size,
  };
}

export function openChats(scenario?: DesktopScenario) {
  const opened = openDaemon(scenario);
  return { ...opened, registry: createChatRegistry(opened.daemon) };
}

/** Chats on a daemon whose events do not say which saved call they are about. */
export function openOlder(scenario?: DesktopScenario) {
  const opened = openDaemon(scenario);
  const daemon: ChatDaemon = {
    ...opened.daemon,
    subscribe: (method, params, { onData, ...handlers }) =>
      opened.daemon.subscribe(method, params, {
        ...handlers,
        onData: (data, kind) => {
          const envelope = structuredClone(data) as EventEnvelope;
          if (kind === "events.event") delete envelope.event.data?.stored_call_id;
          onData(envelope, kind);
        },
      }),
  };
  return { ...opened, daemon, registry: createChatRegistry(daemon) };
}

/** Chats whose daemon does something else before or after a call, where a test needs that moment. */
export function interposed(
  before: (method: string) => void,
  after: (method: string, result: unknown) => void = () => {},
) {
  const opened = openDaemon();
  const daemon: ChatDaemon = {
    call: async <M extends RpcMethod>(method: M, params?: RpcParams<M>) => {
      before(method);
      const result = await opened.daemon.call(method, params as RpcParams<M>);
      after(method, result);
      return result;
    },
    subscribe: async (method, params, handlers) => {
      const subscription = await opened.daemon.subscribe(method, params, handlers);
      before(method);
      return subscription;
    },
  };
  return { ...opened, registry: createChatRegistry(daemon) };
}

/** A command that needs approval. The drive has another request with the id `commandCall` gives. */
export const newCommand = (run: string) => {
  const { approval, ...asked } = commandCall(run);
  return { ...asked, approval: { ...approval, id: "approval_NEW" } };
};

export const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/** Wait for something a chat does in its own time. */
export async function until(isSo: () => unknown, what = "it happens"): Promise<void> {
  const end = Date.now() + 3000;
  while (!isSo()) {
    if (Date.now() > end) assert.fail(`waited too long until ${what}`);
    await wait(5);
  }
}

/** Long enough for a chat to do anything it would do by itself. */
export const settle = () => wait(250);

/** Runs `test` with waits of a second and more made short: what a chat does only now and then. */
export async function hurried(test: () => Promise<void>): Promise<void> {
  const { setTimeout: start } = globalThis;
  const quick = (then: () => void, ms = 0) => start(then, ms < 1000 ? ms : ms / 100);
  globalThis.setTimeout = quick as typeof setTimeout;
  try {
    await test();
  } finally {
    globalThis.setTimeout = start;
  }
}

/** Nothing of the conversation is left to read, after the vault locked. */
export function assertEmpty({ chat, state }: ChatSession): void {
  assert.deepEqual(chat.messages, []);
  assert.equal(chat.error, undefined);
  assert.equal(chat.status, "ready");
  assert.deepEqual(
    { ...state, conversation: state.conversation, unsent: state.unsent, error: state.error },
    {
      phase: "locked",
      older: "none",
      isFollowing: false,
      conversation: undefined,
      unsent: undefined,
      error: undefined,
    },
  );
}

export const textOf = (message: AidexMessage | undefined): string =>
  (message?.parts ?? []).map((part) => (part.type === "text" ? part.text : "")).join("");

type ToolPart = Extract<AidexPart, { type: "dynamic-tool" }>;
export const toolsOf = (message: AidexMessage | undefined): ToolPart[] =>
  (message?.parts ?? []).filter((part): part is ToolPart => part.type === "dynamic-tool");

/** What a person sees of an answer: each part as one line. */
export const outline = (message: AidexMessage | undefined): string[] =>
  (message?.parts ?? []).map((part) => {
    switch (part.type) {
      case "text":
      case "reasoning":
        return `${part.type}: ${part.text}`;
      case "dynamic-tool":
        return `${part.toolName}: ${part.state}`;
      default:
        return part.type;
    }
  });
