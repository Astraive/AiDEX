# Tauri command adapters

`mod.rs` holds thin `#[tauri::command]` adapters; every one runs its work on a blocking worker (`tauri::async_runtime::spawn_blocking`) because daemon IPC, PowerShell volume queries, and daemon launches block. Failures are `BridgeError { code, kind, rpc_code?, message, data? }` (`../error.rs`): daemon errors keep the daemon's stable JSON-RPC code, error-table name, message, and data.

| Command | Args | Returns |
| --- | --- | --- |
| `aidex_status` | — | `AidexStatus { app_version, drive: resolved \| invalid \| none, daemon: running \| stopped \| incompatible \| unauthorized \| error \| no_drive }` |
| `drive_status` | — | `DriveReport { root, source, health?, health_error?, volume?, volume_error? }` (never modifies the drive) |
| `host_profile` | — | `aidex_host::HostProfile` |
| `sandbox_capabilities` | — | `aidex_sandbox::BackendCapabilities` (`probe()`) |
| `daemon_start` / `daemon_stop` | — | `AidexStatus` after the change |
| `rpc_call` | `method`, `params?` | the method's JSON result |
| `rpc_call_long` | `method` (only those in `LONG_CALLS`, `../bridge/connection.rs`), `params?` | the method's JSON result, from a connection of its own, so the shared connection keeps serving other calls. It waits up to 30 minutes for `update.check`, `update.apply`, and `update.rollback`, up to 4 hours for `inference.catalog`, `inference.import`, `inference.model.remove`, `inference.runtime.install`, and `inference.start`, up to 5 minutes for `mcp.start`, `mcp.restart`, and `mcp.tools`, up to 12 minutes for `scm.fetch` and `scm.push`, up to 60 seconds for `emergency.stop`, and up to 5 minutes for each page of `conversation.search` |
| `rpc_subscribe` | `method`, `params?` | `{ subscription, initial }`; notifications arrive as `aidex://notification` `{ subscription, method, data }`, and a daemon-side end as `aidex://subscription-ended` `{ subscription, reason, error? }` |
| `rpc_unsubscribe` | `subscription` | whether it was live |
| `select_drive` | `path` | `AidexStatus` with the chosen drive (memory only) |
| `set_ui_scale` | `percent` (75-125) | nothing; zooms the calling webview (`Webview::set_zoom(percent / 100)`). Out of range is `invalid_params`. The scale is saved in the vault by `appearance.set`, never on the host |

`reports.rs` builds the status shapes without Tauri types and `ui_scale.rs` checks the zoom range; both are unit-tested; the TypeScript mirrors are in `packages/client/src/dto/`.

## Adding a command

1. Write the behaviour as a plain function (in `reports.rs`, `../bridge`, or `../lifecycle`) with a unit test.
2. Add the adapter here, its name to `COMMANDS`, to `tauri::generate_handler!` in `../app.rs`, to the `AppManifest` list in `../../build.rs`, and `allow-<name-with-dashes>` to `../../capabilities/default.json` (a unit test checks all four agree).
3. Add a typed wrapper in `packages/client/src/desktop.ts` and the DTO mirror in `packages/client/src/dto/`.

Daemon methods do not need a command: call them with `call()` / `useRpc()` on the TypeScript side, which use `rpc_call`. A method that can run for minutes belongs in both `LONG_CALLS` and `LONG_RPC_METHODS` (`packages/client/src/rpc.ts`); `call()` then sends it through `rpc_call_long`. A desktop test checks that the two lists agree.
