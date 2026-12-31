# `@aidex/client`

Typed TypeScript access to AiDEX Core for the Tauri apps: wrappers for the desktop and installer Tauri commands, the daemon's JSON-RPC methods proxied through the desktop bridge, stream subscriptions over Tauri events, the error class every command rejects with, and DTO types. TypeScript only; no UI and no React components.

## Entry points

| Import | Contents |
| --- | --- |
| `@aidex/client/bridge` | `isTauri()`, `command(name, args)` (rejects with `AidexError`; outside Tauri with kind `bridge_unavailable`), `listenTo(event, handler)` |
| `@aidex/client/errors` | `AidexError { code, kind, rpcCode?, data? }`, `toAidexError`, `ErrorKind` constants, `BridgeErrorPayload`, `ServiceErrorCode` |
| `@aidex/client/desktop` | `aidexStatus`, `driveStatus`, `sandboxCapabilities`, `startDaemon`, `stopDaemon`, `selectDrive(path)`, `setUiScale(percent)` |
| `@aidex/client/installer` | `listDrives`, `inspectTarget(target)`, `findPackage`, `choosePackage`, `checkInstall(target, path)`, `startInstall(target, path)`, `installStatus(id)`, `currentInstall`, `cancelInstall(id)`, `launchInstalled(id)` |
| `@aidex/client/host` | `hostProfile()` (both apps) |
| `@aidex/client/rpc` | `call(method, params)` typed by `RpcMethods` (methods in `LONG_RPC_METHODS`, which can run for minutes, go through `rpc_call_long` on a connection of their own), `callUntyped`, `subscribe(method, params, { onData, onEnd })` |
| `@aidex/client/chat` | Conversations as AI SDK chats: `createChatRegistry`, `ChatSession`, `AidexChatTransport`, `toMessages` and the message types (see [Chats](#chats)) |
| `@aidex/client/testing` | Mock hosts for browser tests (see [Browser tests](#browser-tests)); runs in Node and is never imported by an app |
| `@aidex/client/format` | `formatBytes`, `formatDuration`, `bytesToGb`, `UNKNOWN` |
| `@aidex/client/dto/<name>` | One module per area: `daemon` (event envelopes, stream notifications and watermarks), `events` (payloads of a run's events by type, and which types are never stored), `vault` (status and value-free secret metadata), `updates` (`update.*` reports), `sessions` (conversations, runs, approvals, checkpoints and their paged lists), `spaces` (spaces and their settings), `runtime` (external runtimes and managed accounts), `auth` (browser sign-in flows), `models`, `execution`, `artifacts`, `attachments`, `skills`, `mcp`, `plugins`, `web`, `inference`, `preferences`, `workspace`, `files`, `git`, `memory`, `host`, `drive`, `sandbox`, `status`, `installer` |

`subscribe` attaches its `aidex://notification` and `aidex://subscription-ended` listeners before calling `rpc_subscribe`, so notifications sent before the call returns are delivered in order. It resolves to `{ id, initial, unsubscribe }`.

## Errors

Every command rejects with `BridgeErrorPayload { code, kind, rpc_code?, message, data? }`, normalized to `AidexError`. `code` is the cross-service `aidex_core::ServiceErrorCode`; `kind` is the stable identifier to branch on: a daemon error-table name (`method_not_found`, `invalid_params`, `vault_locked`, `policy_denied`, ... in `protocol/commands/README.md`), a drive error kind (`missing_manifest`, `not_removable`, `migration_required`, ...), or a bridge kind (`bridge_unavailable`, `no_drive`, `daemon_unavailable`, `daemon_not_found`, `subscription_limit`, `invalid_method`). Never branch on `message`.

## DTOs

The DTO files are hand-written mirrors of Rust serde output; each names its canonical Rust type. Until schema-driven generation exists (`protocol/`), change the Rust type and its mirror in the same commit. `EventKind` is deliberately open (`{ type: string; data?: Record<string, unknown> }`) because the event catalog keeps growing; `dto/events.ts` types the payloads screens read (`EventPayloads`) and lists the types that are sent once and never stored (`EPHEMERAL_EVENTS`), of which `LIVE_DETAIL_EVENTS` carry a run's private content.

`src/fixtures/<domain>.ts` holds params sent to and results recorded from `aidexd` over JSON-RPC on a scratch drive (ids and times as recorded, drive paths shortened), each checked with `satisfies` against its `RpcMethods` entry or DTO, so a missing or unknown field fails `check`. Re-record the affected fixture when a Rust type changes. No app imports them.

## Adding a daemon method

Methods are typed per domain in `src/methods/<domain>.ts`, and `RpcMethods` is the intersection of those files. Add the params/result types under `src/dto/` and an entry to the domain's file; desktop screens then call it with `useRpc`. No Tauri change is needed. Prefer a typed entry over `callUntyped`, and add a recorded fixture for a result the desktop depends on. Domains with an empty file (`terminal`, `themes`, ...) have no daemon method yet.

A new Tauri command gets an entry in `src/methods/desktop.ts` or `src/methods/installer.ts` and a wrapper in `src/desktop.ts` or `src/installer.ts`.

## Chats

`src/chat` turns a conversation into the messages of an AI SDK `Chat` and follows its runs over daemon events. The daemon owns a run; a chat reads it.

```ts
const chats = createChatRegistry(); // once, outside React

// In a component. `open` returns the same chat each time, until it is closed or `unlock` is called.
const session = chats.open(conversationId);
const { messages, status, error } = useChat({ chat: session.chat, throttle: CHAT_THROTTLE_MS });
const state = useSyncExternalStore(session.subscribe, () => session.state);
```

- **Acting** goes through `ChatSession`, once per call: `send`, `resend`, `respond` (an approval, with its fingerprint), `reply` (the questions of a runtime) and `stop`. Do not use `regenerate`, `addToolApprovalResponse` or `sendAutomaticallyWhen` of the SDK: the transport refuses what they ask for, because the daemon goes on by itself. `chat.stop()` only stops following; the run goes on, and stays left until the chat is asked for it (`load`, `reconnect`, `stop`, `respond`, `reply`, `send`) or another run starts. `stop`, `respond` and `reply` work without a connection to the run, too, and follow it again to show what came of them, even when the daemon refuses an answer. `send` first reads what happened while nothing was followed. It throws, and sends nothing, when that cannot be read, when the last run turns out to go on, or while a refused message is unsent.
- **A message** is a user message, or the one answer of a root run, with the run's id. `metadata.run.status` says how an answer ended. Tool calls are `dynamic-tool` parts: `approvalOf(part)` is the request to answer, and `toolDetails(part)` says where the whole arguments and result are saved (`history.read`) and, where it is certain which call was meant, what the run said about it. `toolCallId` is the part's own. The id a call is saved with is not, because a provider can give several calls of an answer the same one: it is `toolDetails(part).call_id`, and `run.tool_output` needs `result.index` with it. A request is shown on the call its events name (`stored_call_id`), unless it asks for something else than that call says it does. Where several calls have that id, or an older daemon names none, the order and the arguments tell, and a request that fits no call stands on its own. A call of another program with a request shows the tool and the arguments of the request, because those are what a person approves.
- **What is saved wins.** Events bring text early, and tell when to read the conversation; a completed answer is only what is saved of it. Live details (reasoning, usage, todos, questions, output of other programs) are shown while the app is open and are gone afterwards. In `live.usage`, `null` is what the run did not report.
- **Open questions** are in no saved record either, but the run waits for their answers. A chat that did not hear all events of a run (opened later, left, disconnected, locked) reads `runtime.session.get` for `live.questions` and `live.queue`, and so do `load`, `respond` and `reply`. When that read fails, the run is shown with what is known, and its next read asks again.
- **Requests of child runs** are in no message: an answer holds only those of its own root run. They are in `state.conversation.approvals` with the child's `run_id`, and a screen has to show the pending ones from there, or the child waits with nobody to answer it. `respond` takes them, too.
- **An answer ends** only when the daemon says that the run completed, failed, was cancelled or was interrupted, by an event or by what it saved. A daemon that stopped and came back does not tell of a run it interrupted, so a followed run is read again after `stop`, `respond`, `load` and `reconnect`. Nothing is read on a timer. A lost connection is a network error with `isFollowing: false`. A run that cannot be read any more, after a few more tries, is the same error, but `isFollowing` stays true: what others start in the conversation is still heard. `reconnect()` goes on from either. Nothing reconnects by itself.
- **A refused message** is `state.unsent`: `resend()` sends it again under the same command id, and `takeBack()` returns it to the composer.
- **A locked vault** takes the messages, the unsent message and the error of every open chat with it, as soon as an event tells one of them or the daemon refuses one of them something. Call `chats.lock()` as well when the app learns of it another way. A chat with the phase `locked` stays that way and asks for nothing more. Call `chats.unlock()` once `vault.status` says that the vault is unlocked, which another program can have done, too, and render again: `open` then returns a new chat, which reads the conversation.
- Every chat shares one subscription (the app can hold 16), and `loadOlder()` puts one more page in front. The daemon has to know `run.interrupted` (`protocol/events/README.md`), as the one the app comes with does: an older one refuses the subscription, and every message stays unsent.

Unit tests run chats against the mock desktop host (`src/chat/openChats.ts`).

## Browser tests

`src/testing` holds a mock host for each app: it answers the Tauri commands and daemon methods from an in-memory drive, so the static export runs in a plain browser. The Playwright specs in `apps/<app>/e2e` bundle it with `bun build` and inject it with `addInitScript`; no app file imports it, and `release.spec.ts` fails if its marker shows up in an export.

```sh
bun run test:e2e                                 # build both exports, then run every spec
bun run test:e2e --project=desktop               # one app
bun run test:e2e --project=desktop --no-deps     # keep the last export; only the specs changed
```

The exports are served on `AIDEX_E2E_PORT` (default `3313`) as `desktop.localhost` and `installer.localhost`. Screenshots go to `dist/e2e/<app>/`, which Git ignores. A test fails when the page logs an error or requests anything from another origin.

- **Scenarios** are listed in `src/testing/<app>/options.ts`: `await open({ scenario: "locked" })`.
- **Handlers** live in one file per domain and are typed against `RpcMethods`, so a changed method or DTO fails `check`. A method without a handler logs an error and fails the test that called it: add the handler with the method.
- **Records** opened by `routes.spec.ts` come from the `live` scenario. A new page is picked up from `pageIds` (`apps/desktop/src/lib/routes.ts`); add its record ids there when it shows one. Write conversation records with the builders of `src/testing/desktop/nativeView.ts`: they cut long messages, arguments and previews to the daemon's limits and set the `truncated` flags.
- **Runs** follow the rules of the native engine (`src/testing/desktop/runs.ts`): one active root run per conversation, one open approval per run, and the daemon's refusal for anything else. A run waits for the test: after an approval is answered it only runs, and `chat.proceed(runId)` takes it to its next approval. The calls it still has to ask for are its `pendingCalls`. `chat.ask(runId, request)` has a run ask for a call the test makes up, `chat.question(runId, text)` has one ask the user something, which stays open in `runtime.session.get` until `runtime.session.answer` or the end of the run, and `chat.callTools(runId, calls, text)` saves a message of the run with its calls, which the run then handles in order; `fileWrite(bytes)`, `fileEdit(count)` and `folderDelete(count)` make requests too large for `approval.list` (`folderDelete` names the first 200 files and counts the rest, as `fs_delete` does).
- **The running host** is `window.__AIDEX_MOCK_HOST__`. Use `emit(event, scope)` for any daemon event, `chat.stream(runId, text)`, `chat.save`, `chat.ask`, `chat.question`, `chat.callTools`, `chat.begin`, `chat.answer`, `chat.proceed(runId)` and `chat.finish(runId, …)` for a run, `endSubscriptions(reason)` for a dropped connection, `respond(method, result)` for a one-off answer, `fail(method, { times, answered })` for calls that are refused, and `calls` to see what the page asked for.

Specs check behaviour that survives a restyle: landmarks, roles, field states and what the host was asked to do.

## Checks

```sh
bun run --cwd packages/client check
bun run --cwd packages/client test
```
