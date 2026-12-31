// The mock desktop host: every Tauri command the desktop calls, answered from one in-memory drive.
import type { EventEnvelope, EventKind, EventScope, SubscribeParams } from "../../dto/daemon";
import type { TerminalAttachParams } from "../../dto/terminal";
import type { RpcMethod, RpcResult } from "../../rpc";
import { createEventLog, type EventSink } from "../events";
import { refuse, reject, type HandlerTable } from "../handlers";
import { approvalsHandlers } from "./approvals";
import { artifactsHandlers } from "./artifacts";
import { attachmentsHandlers } from "./attachments";
import { authHandlers } from "./auth";
import { automationsHandlers } from "./automations";
import { createChat, type ChatScript } from "./chat";
import { checkpointsHandlers } from "./checkpoints";
import { cleanupHandlers } from "./cleanup";
import { conversationHandlers } from "./conversation";
import { conversationMetaHandlers } from "./conversationMeta";
import { liveRecords } from "./conversationRecords";
import { daemonHandlers } from "./daemon";
import { driveCommands, requireDaemon } from "./drive";
import { eventsHandlers } from "./events";
import { inferenceHandlers } from "./inference";
import { mcpHandlers } from "./mcp";
import { memoryHandlers } from "./memory";
import { modelsHandlers } from "./models";
import type { DesktopOptions } from "./options";
import { pluginsHandlers } from "./plugins";
import { policyHandlers } from "./policy";
import { remoteHandlers } from "./remote";
import { runtimeHandlers } from "./runtime";
import { runtimeSessionHandlers } from "./runtimeSession";
import { scmHandlers } from "./scm";
import { settingsHandlers } from "./settings";
import { skillsHandlers } from "./skills";
import { spacesHandlers } from "./spaces";
import type { DesktopState } from "./state";
import { createTerminals } from "./terminal";
import { themesHandlers } from "./themes";
import { updatesHandlers } from "./updates";
import { usageHandlers } from "./usage";
import { lockVault, vaultHandlers } from "./vault";
import { webHandlers } from "./web";
import { workspaceHandlers } from "./workspace";
import { worktreesHandlers } from "./worktrees";

export type DesktopHost = {
  /** Answer one Tauri command, or throw the rejection the bridge sends. */
  invoke: (command: string, args?: Record<string, unknown>) => Promise<unknown>;
  /** Commands and daemon methods the page asked for, in order (`rpc_*` by their method). */
  readonly calls: readonly string[];
  /** Calls not answered yet: `0` once the page has what it asked for. */
  pending: () => number;
  /** Publish an event to the page's streams, as the daemon does. */
  emit: (event: EventKind, scope?: EventScope) => EventEnvelope;
  /** Send an envelope once more as it is: a duplicate, or one out of order. */
  deliver: (envelope: EventEnvelope) => void;
  /** End every open stream; the page reconnects after a delay. */
  endSubscriptions: (reason: string) => void;
  /** Lock the vault from outside the app, as the idle lock does. */
  lockVault: () => void;
  /** Answer `method` with `result` from now on. */
  respond: <M extends RpcMethod>(method: M, result: RpcResult<M>) => void;
  /** Fail the next `times` calls of `method` (default 1), after `answered` more were answered. */
  fail: (method: RpcMethod, options?: { times?: number; answered?: number }) => void;
  /** Move runs along: stream their output, go on after an approval, and end them. */
  chat: ChatScript;
};

/** Calls whose effect a drive keeps, replayed in the next load under `persist`. */
const LASTING: ReadonlySet<string> = new Set([
  "vault.init",
  "vault.unlock",
  "vault.lock",
  "vault.secret.set",
  "runtime.add",
  "provider.add",
  "model.use",
  "settings.set",
  "workspace.add",
  "workspace.create_drive",
  "workspace.select",
  "conversation.create",
]);
const KEPT = "aidex-mock-changes";
const LOCKED = "aidex-mock-locked";

const locks: Pick<Storage, "getItem" | "setItem" | "removeItem"> =
  typeof sessionStorage === "undefined"
    ? { getItem: () => null, setItem: () => undefined, removeItem: () => undefined }
    : sessionStorage;

function keptChanges(persist = false) {
  const past: [string, unknown][] = persist ? JSON.parse(locks.getItem(KEPT) ?? "[]") : [];
  const changes = [...past];
  return {
    past,
    add(method: string, params: unknown) {
      if (method === "vault.lock") locks.setItem(LOCKED, "yes");
      if (method === "vault.unlock") locks.removeItem(LOCKED);
      if (!persist) return;
      changes.push([method, params]);
      locks.setItem(KEPT, JSON.stringify(changes));
    },
  };
}

/** Reads that load records; the `errors` scenario fails them. */
const loadsRecords = (method: string): boolean =>
  /list|providers|get$/.test(method) && !/^(settings|appearance|vault)\./.test(method);

export function createDesktopHost(options: DesktopOptions, sink: EventSink): DesktopHost {
  const scenario = options.scenario ?? "live";
  const empty = scenario === "empty" || scenario === "setup";
  const state: DesktopState = {
    scenario,
    theme: options.theme ?? "dark",
    empty,
    vault: scenario === "setup" ? "missing" : scenario === "locked" ? "locked" : "unlocked",
    ...(empty ? { conversations: [], pendingCalls: new Map() } : liveRecords()),
    events: createEventLog(sink, () => state.vault === "unlocked"),
  };
  const chat = createChat(state);
  const workspace = workspaceHandlers(state);
  const terminals = createTerminals(state, sink, workspace);

  const methods: HandlerTable = {
    ...approvalsHandlers(state),
    ...artifactsHandlers(state),
    ...attachmentsHandlers(state),
    ...authHandlers(state),
    ...automationsHandlers(),
    ...chat.handlers,
    ...checkpointsHandlers(state),
    ...cleanupHandlers(),
    ...conversationHandlers(state),
    ...conversationMetaHandlers(state),
    ...daemonHandlers(),
    ...eventsHandlers(state),
    ...inferenceHandlers(state),
    ...mcpHandlers(state),
    ...memoryHandlers(state),
    ...modelsHandlers(state),
    ...pluginsHandlers(state),
    ...policyHandlers(state),
    ...remoteHandlers(),
    ...runtimeHandlers(state),
    ...runtimeSessionHandlers(state, chat.send),
    ...scmHandlers(state),
    ...settingsHandlers(state),
    ...skillsHandlers(state),
    ...spacesHandlers(state),
    ...terminals.handlers,
    ...themesHandlers(),
    ...updatesHandlers(),
    ...usageHandlers(),
    ...vaultHandlers(state),
    ...webHandlers(state),
    ...workspace,
    ...worktreesHandlers(),
  } as HandlerTable;
  const commands = driveCommands(state) as HandlerTable;
  const replies = new Map<string, unknown>();
  const failures = new Map<string, { times: number; answered: number }>();
  const calls: string[] = [];
  let pending = 0;
  const kept = keptChanges(options.persist);

  const rpc = (method: string, params: unknown): unknown => {
    requireDaemon(state);
    const failure = failures.get(method);
    if (failure && failure.answered-- <= 0) {
      if (--failure.times <= 0) failures.delete(method);
      return refuse("internal", "database disk image is malformed");
    }
    if (replies.has(method)) return replies.get(method);
    const handler = methods[method];
    if (!handler) {
      // Reported loudly: the page met a call this mock does not know.
      console.error(`[mock host] no answer for ${method}`);
      return refuse("method_not_found", `method \`${method}\` is not available`);
    }
    if (scenario === "errors" && loadsRecords(method))
      refuse("internal", "database disk image is malformed");
    const result = handler(params ?? undefined);
    if (method === "emergency.stop") terminals.endAll();
    if (LASTING.has(method)) kept.add(method, params);
    return result;
  };
  const answer = (command: string, args: Record<string, unknown>): unknown => {
    switch (command) {
      case "rpc_call":
      case "rpc_call_long":
        return rpc(String(args.method), args.params);
      case "rpc_subscribe":
        requireDaemon(state);
        if (args.method === "terminal.attach")
          return terminals.attach(args.params as TerminalAttachParams);
        if (args.method !== "events.subscribe")
          return refuse("method_not_found", `method \`${String(args.method)}\` is not available`);
        return state.events.subscribe((args.params ?? {}) as SubscribeParams);
      case "rpc_unsubscribe":
        return (
          terminals.unsubscribe(String(args.subscription)) ||
          state.events.unsubscribe(String(args.subscription))
        );
      default: {
        const handler = commands[command];
        if (handler) {
          const result = handler(args);
          if (command === "select_drive") kept.add(command, args);
          return result;
        }
        console.error(`[mock host] no answer for command ${command}`);
        return reject({ code: "internal", kind: "internal", message: `unknown command ${command}` });
      }
    }
  };

  // What an earlier load of the page changed, made again before this one asks.
  for (const [method, params] of kept.past) (methods[method] ?? commands[method])?.(params);
  // A locked drive stays locked over a reload, which is how the app returns to the unlock screen.
  if (locks.getItem(LOCKED)) state.vault = "locked";

  return {
    calls,
    pending: () => pending,
    async invoke(command, args = {}) {
      calls.push(command.startsWith("rpc_call") ? String(args.method) : command);
      pending += 1;
      if (scenario === "slow") return new Promise(() => undefined);
      try {
        // Rust answers from another process: never in the same turn, and never sharing objects.
        await Promise.resolve();
        return structuredClone(answer(command, args));
      } finally {
        pending -= 1;
      }
    },
    emit: state.events.emit,
    deliver: state.events.deliver,
    endSubscriptions: (reason) => {
      state.events.endSubscriptions(reason);
      terminals.endStreams(reason);
    },
    lockVault: () => void lockVault(state),
    respond: (method, result) => void replies.set(method, result),
    fail: (method, { times = 1, answered = 0 } = {}) => void failures.set(method, { times, answered }),
    chat: chat.script,
  };
}
