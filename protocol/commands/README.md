# Command contracts: daemon IPC (contract version 2)

Local frontends (the `aidex` CLI today; desktop and mobile bridges later) reach
backend services through `aidexd` using JSON-RPC 2.0. The Rust types in
`crates/aidexd` (`rpc`, `errors`, `handshake`, `methods::*`) are canonical for
this transport until the method DTOs move into the generated `aidex-core`
contract. Sensitive operations must retain broker and approval semantics from
the security specification; possession of the endpoint capability is not an
authorization decision.

## Discovery

`<drive>/.aidex/runtime/daemon.json` (owner-only 0600 on Unix):

```json
{"version": 2, "pid": 1234, "port": 49731, "token": "<capability>"}
```

`token` is the 256-bit OS-random capability as 64 hex characters. On Windows it
is stored DPAPI-protected (current-user scope, base64). A `version` other than 2
is reported as incompatible; such an endpoint is removed by `aidex daemon start`
only when its port is unreachable.

## Framing

- TCP to `127.0.0.1:<port>` only. One persistent connection per client.
- UTF-8, one JSON-RPC 2.0 object per line, terminated by `\n` (a trailing `\r`
  is tolerated; blank lines are ignored).
- At most 1 MiB (1,048,576 bytes) per line excluding the newline. A larger line
  is answered with `message_too_large` and the connection is closed. The daemon
  never emits larger lines; an oversized result becomes a `message_too_large` error.
- Batches are not supported (`invalid_request`). Members outside `jsonrpc`,
  `method`, `params`, `id`, `result`, and `error` are rejected. `params` must be
  an object or array when present. Ids are strings or integers.
- Requests on a connection are handled in order. Notifications from the client
  (no `id`) get no reply.

## Handshake

The first message must be this request, within 5 seconds and at most 4 KiB:

```json
{"jsonrpc":"2.0","id":0,"method":"aidex.handshake",
 "params":{"contract_version":2,"token":"<capability>","client":{"name":"aidex-cli","version":"0.1.0"}}}
```

`client.name` is 1-64 characters of `[A-Za-z0-9._-]`; `client.version` is 1-64
printable ASCII characters. They identify, they do not authenticate. Success:

```json
{"jsonrpc":"2.0","id":0,"result":{"contract_version":2,"server":{"name":"aidexd","version":"0.1.0"},"connection_id":7}}
```

Any other first message gets `handshake_required`; an unsupported version gets
`incompatible_version` with `data: {"supported": [2], "requested": N}` (checked
before the capability); a wrong capability gets `unauthorized` (constant-time
comparison); malformed params get `invalid_params`. Each failure is answered
once and the connection is closed. A second `aidex.handshake` on an
authenticated connection is `invalid_request`.

## Method naming

- Methods are `<domain>.<verb>`: lowercase ASCII segments of letters, digits,
  and `_`, at least two segments, at most 128 bytes (`daemon.status`,
  `events.replay`, `models.list_local`).
- `aidex.*` is reserved for the transport.
- Streams are `<domain>.subscribe` and emit `<domain>.event` notifications
  (`terminal.attach` names its own).
- Params and results are JSON objects with closed (`deny_unknown_fields`)
  schemas; absent params mean `{}`.

## Streams

A subscribe call returns `{"subscription": "sub-3", "data": <method result>}`.
The response is always written before the first notification, and each
notification is:

```json
{"jsonrpc":"2.0","method":"events.event","params":{"subscription":"sub-3","data":{...}}}
```

The client ends a stream with `aidex.unsubscribe` `{"subscription": "sub-3"}`
(request or notification). When the daemon ends one it sends
`aidex.unsubscribed` `{"subscription": "sub-3", "reason": "completed"}`. At most
64 subscriptions per connection.

## Backpressure and closing

Each connection has a bounded outbound queue (1024 messages / 16 MiB). A client
that stops reading is disconnected as `slow_consumer` rather than slowing other
clients or growing daemon memory; resume from your own cursor after
reconnecting. Before the daemon closes a connection it attempts

```json
{"jsonrpc":"2.0","method":"aidex.closing","params":{"code":-32014,"message":"daemon is stopping"}}
```

(`shutting_down` on stop or drive removal, `slow_consumer` on overflow). At
most 64 concurrent connections are accepted; extras receive one `server_busy`
error with `id: null` and are closed.

## Error codes

Codes are stable within contract version 2; new codes are appended, never
renumbered. Messages are for humans and never contain secrets.

| Code | Name | Meaning | `ServiceErrorCode` | CLI exit |
| --- | --- | --- | --- | --- |
| -32700 | `parse_error` | Line is not valid UTF-8 JSON | `invalid_argument` | 1 |
| -32600 | `invalid_request` | Not an acceptable JSON-RPC 2.0 message | `invalid_argument` | 1 |
| -32601 | `method_not_found` | No such method (daemon older than client?) | `not_found` | 10 |
| -32602 | `invalid_params` | Params rejected | `invalid_argument` | 2 |
| -32603 | `internal` | Daemon failure; maps `internal` | `internal` | 1 |
| -32001 | `invalid_argument` | Domain rejected an argument | `invalid_argument` | 2 |
| -32002 | `not_found` | Entity or history not found (e.g. expired event cursor, `data.reason = "cursor_expired"`) | `not_found` | 8 |
| -32003 | `permission_denied` | Not permitted | `permission_denied` | 6 |
| -32004 | `conflict` | State conflict | `conflict` | 1 |
| -32005 | `incompatible_version` | Contract or data version mismatch | `incompatible_version` | 10 |
| -32006 | `unavailable` | Service temporarily unavailable | `unavailable` | 3 |
| -32010 | `unauthorized` | Handshake capability rejected | `permission_denied` | 5 |
| -32011 | `handshake_required` | First message was not the handshake, or it timed out | `permission_denied` | 5 |
| -32012 | `message_too_large` | Line over 1 MiB (handshake: 4 KiB) | `invalid_argument` | 1 |
| -32013 | `server_busy` | Connection or subscription limit reached | `unavailable` | 3 |
| -32014 | `shutting_down` | Daemon stopping or drive removed | `unavailable` | 3 |
| -32015 | `slow_consumer` | Outbound queue overflowed; connection dropped | `unavailable` | 3 |
| -32020 | `vault_locked` | Vault locked, or wrong passphrase/recovery key (`data.reason`: `locked`, `wrong_passphrase`, `wrong_recovery_key`) | `permission_denied` | 5 |
| -32021 | `policy_denied` | Reserved for broker/policy: denied by policy | `permission_denied` | 6 |
| -32022 | `model_unavailable` | Reserved for models/providers: nothing usable | `unavailable` | 7 |
| -32023 | `cancelled` | Operation cancelled or interrupted | `unavailable` | 9 |

Domain errors carrying an `aidex_core::ServiceErrorCode` map to -32001..-32006
(and `internal` to -32603).

## Commands

Each domain has its own file, with one table row per method (contract version
2). A test in `crates/aidexd` compares these tables with the methods the daemon
registers: a method without a row, a row without a method, and a method in two
tables all fail. The test reads the first cell of the rows below a
`| Method | Params | Result |` header.

| File | Methods | About |
| --- | --- | --- |
| [daemon.md](daemon.md) | `daemon.*` | The daemon process |
| [events.md](events.md) | `events.*` | The event log: replay and live subscription |
| [vault.md](vault.md) | `vault.*` | The vault, its passphrase and secrets |
| [settings.md](settings.md) | `settings.*`, `appearance.*`, `model.preferences.*` | Preferences that travel with the drive |
| [models.md](models.md) | `model.*`, `provider.*`, `network.*` | Models, provider accounts and the offline switch |
| [auth.md](auth.md) | `auth.*` | Browser sign-in to a provider account |
| [inference.md](inference.md) | `inference.*` | Models that run on this computer |
| [web.md](web.md) | `web.*` | Web search and fetch |
| [runtime.md](runtime.md) | `runtime.*` | External agent runtimes and their accounts |
| [runtime-session.md](runtime-session.md) | `runtime.session.*` | Steering, interrupting and answering a runtime while it works |
| [conversation.md](conversation.md) | `conversation.*`, `message.*`, `agent.*`, `run.*`, `approval.*`, `history.*`, `checkpoint.*`, `execution.*` | Conversations and the runs in them |
| [spaces.md](spaces.md) | `space.*` | Groups of conversations with shared instructions and defaults |
| [attachments.md](attachments.md) | `attachment.*` | Files sent with a message |
| [artifacts.md](artifacts.md) | `artifact.*` | Files produced by runs |
| [workspace.md](workspace.md) | `workspace.*` | Project folders, their files and git state |
| [scm.md](scm.md) | `scm.*` | Source control: changes, commits, branches and remotes |
| [terminal.md](terminal.md) | `terminal.*` | Terminals of the user in a workspace |
| [context.md](context.md) | `context.*`, `memory.*`, `rules.*`, `native.memory.*` | Workspace index, context packs and memory |
| [session.md](session.md) | `session.*` | Portable agent session records |
| [tools.md](tools.md) | `tool.*`, `broker.approval.*`, `policy.*`, `emergency.*` | The execution broker, policy and emergency stop |
| [mcp.md](mcp.md) | `mcp.*` | MCP servers |
| [skills.md](skills.md) | `skill.*` | Skills |
| [plugins.md](plugins.md) | `plugin.*` | Plugins |
| [update.md](update.md) | `update.*` | Updates of the bundle on the drive |
