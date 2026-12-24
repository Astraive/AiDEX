# `@aidex/client`

Typed TypeScript access to AiDEX Core for the Tauri apps: wrappers for the desktop and installer Tauri commands, the daemon's JSON-RPC methods proxied through the desktop bridge, stream subscriptions over Tauri events, the error class every command rejects with, and DTO types. TypeScript only; no UI and no React.

## Entry points

| Import | Contents |
| --- | --- |
| `@aidex/client/bridge` | `isTauri()`, `command(name, args)` (rejects with `AidexError`; outside Tauri with kind `bridge_unavailable`), `listenTo(event, handler)` |
| `@aidex/client/errors` | `AidexError { code, kind, rpcCode?, data? }`, `toAidexError`, `ErrorKind` constants, `BridgeErrorPayload`, `ServiceErrorCode` |
| `@aidex/client/desktop` | `aidexStatus`, `driveStatus`, `sandboxCapabilities`, `startDaemon`, `stopDaemon`, `selectDrive(path)`, `setUiScale(percent)` |
| `@aidex/client/installer` | `listDrives`, `inspectTarget(target)`, `findPackage`, `choosePackage`, `checkInstall(target, path)`, `startInstall(target, path)`, `installStatus(id)`, `currentInstall`, `cancelInstall(id)`, `launchInstalled(id)` |
| `@aidex/client/host` | `hostProfile()` (both apps) |
| `@aidex/client/rpc` | `call(method, params)` typed by `RpcMethods` (methods in `LONG_RPC_METHODS`, which can run for minutes, go through `rpc_call_long` on a connection of their own), `callUntyped`, `subscribe(method, params, { onData, onEnd })` |
| `@aidex/client/chat` | Reserved for the chat transport over daemon events; empty so far |
| `@aidex/client/testing` | Mock hosts for browser tests (see [Browser tests](#browser-tests)); runs in Node and is never imported by an app |
| `@aidex/client/format` | `formatBytes`, `formatDuration`, `bytesToGb`, `UNKNOWN` |
| `@aidex/client/dto/<name>` | One module per area: `daemon` (events, stream notifications and watermarks, live delta payloads), `vault` (status and value-free secret metadata), `updates` (`update.*` reports), `sessions` (conversations, runs, approvals, checkpoints and their paged lists), `spaces` (spaces and their settings), `runtime` (external runtimes and managed accounts), `auth` (browser sign-in flows), `models`, `execution`, `artifacts`, `attachments`, `skills`, `mcp`, `plugins`, `web`, `inference`, `preferences`, `workspace`, `files`, `git`, `memory`, `host`, `drive`, `sandbox`, `status`, `installer` |

`subscribe` attaches its `aidex://notification` and `aidex://subscription-ended` listeners before calling `rpc_subscribe`, so notifications sent before the call returns are delivered in order. It resolves to `{ id, initial, unsubscribe }`.

## Errors

Every command rejects with `BridgeErrorPayload { code, kind, rpc_code?, message, data? }`, normalized to `AidexError`. `code` is the cross-service `aidex_core::ServiceErrorCode`; `kind` is the stable identifier to branch on: a daemon error-table name (`method_not_found`, `invalid_params`, `vault_locked`, `policy_denied`, ... in `protocol/commands/README.md`), a drive error kind (`missing_manifest`, `not_removable`, `migration_required`, ...), or a bridge kind (`bridge_unavailable`, `no_drive`, `daemon_unavailable`, `daemon_not_found`, `subscription_limit`, `invalid_method`). Never branch on `message`.

## DTOs

The DTO files are hand-written mirrors of Rust serde output; each names its canonical Rust type. Until schema-driven generation exists (`protocol/`), change the Rust type and its mirror in the same commit. `EventKind` is deliberately open (`{ type: string; data?: Record<string, unknown> }`) because the event catalog is being expanded; `daemon.ts` types the payloads screens read (`AgentDelta`, `AgentRunDelta`, `StreamWatermark`).

`src/fixtures/<domain>.ts` holds params sent to and results recorded from `aidexd` over JSON-RPC on a scratch drive (ids and times as recorded, drive paths shortened), each checked with `satisfies` against its `RpcMethods` entry or DTO, so a missing or unknown field fails `check`. Re-record the affected fixture when a Rust type changes. No app imports them.

## Adding a daemon method

Methods are typed per domain in `src/methods/<domain>.ts`, and `RpcMethods` is the intersection of those files. Add the params/result types under `src/dto/` and an entry to the domain's file; desktop screens then call it with `useRpc`. No Tauri change is needed. Prefer a typed entry over `callUntyped`, and add a recorded fixture for a result the desktop depends on. Domains with an empty file (`terminal`, `themes`, ...) have no daemon method yet.

A new Tauri command gets an entry in `src/methods/desktop.ts` or `src/methods/installer.ts` and a wrapper in `src/desktop.ts` or `src/installer.ts`.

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
- **Records** opened by `routes.spec.ts` come from the `live` scenario. A new page is picked up from `pageTitles`; add its record ids there when it shows one. Write conversation records with the builders of `src/testing/desktop/nativeView.ts`: they cut long messages, arguments and previews to the daemon's limits and set the `truncated` flags.
- **Runs** follow the rules of the native engine (`src/testing/desktop/runs.ts`): one active root run per conversation, one open approval per run, and the daemon's refusal for anything else. A run waits for the test: after an approval is answered it only runs, and `chat.proceed(runId)` takes it to its next approval. The calls it still has to ask for are its `pendingCalls`. `chat.ask(runId, request)` has a run ask for a call the test makes up; `fileWrite(bytes)`, `fileEdit(count)` and `folderDelete(count)` make requests too large for `approval.list` (`folderDelete` names the first 200 files and counts the rest, as `fs_delete` does).
- **The running host** is `window.__AIDEX_MOCK_HOST__`. Use `emit(event, scope)` for any daemon event, `chat.stream(runId, text)`, `chat.proceed(runId)` and `chat.finish(runId, …)` for a run, `endSubscriptions(reason)` for a dropped connection, `respond(method, result)` for a one-off answer, `fail(method, { times, answered })` for calls that are refused, and `calls` to see what the page asked for.

Specs check behaviour that survives a restyle: landmarks, roles, field states and what the host was asked to do.

## Checks

```sh
bun run --cwd packages/client check
bun run --cwd packages/client test
```
