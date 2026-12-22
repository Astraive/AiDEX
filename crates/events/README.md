# `aidex-events`

The AiDEX event contract: a closed, typed catalog of product events, a versioned
envelope, a durable SQLite log with one global cursor per drive, filtered replay,
bounded push subscriptions, the `EventSink` emit interface for domain crates, and
the credential redactor every text field goes through. The wire catalog is
documented in [`protocol/events/README.md`](../../protocol/events/README.md).

## API

```rust
use aidex_events::*;

// Open (or create, or migrate a PR #40 database in place). The directory must exist.
let log = EventLog::open(dir.join("events.sqlite3"), RetentionPolicy::default())?;

// Emit. Domain crates take `&dyn EventSink` / `Arc<dyn EventSink>`, never the log itself.
let cursor: Cursor = log.emit(
    EventScope::session(workspace_id, session_id),
    EventKind::ToolRequested {
        call_id, tool_id, summary: "read src/main.rs".into(), risk: RiskLevel::Low, stored_call_id: None,
    },
)?;
let envelope: EventEnvelope = log.append(EventScope::global(), EventKind::DriveSafeToRemove {})?;

// Replay strictly after an acknowledged cursor (1..=256 per page).
let page: ReplayPage = log.replay(&EventFilter::for_workspace(ws).with_kind("tool"), Cursor::ZERO, 256)?;
// page.events, page.next_cursor (resume after this), page.has_more

// Subscribe: history first, then live events and consumed durable watermarks.
let mut subscription = log.subscribe(EventFilter::all(), last_acknowledged)?;
while let Some(item) = subscription.next_timeout(Duration::from_secs(1))? {
    if let Some(envelope) = item.event {
        process_event(&envelope)?;
        if envelope.is_durable() { last_acknowledged = envelope.cursor; }
    } else {
        last_acknowledged = item.cursor;
    }
}

log.latest_cursor()?; log.oldest_cursor()?; log.prune()?;
log.import_legacy(&old_pr40_file)?; // read-only, once, only into an empty log

// Tests in other crates
let sink = MemoryEventSink::new(); /* ... */ sink.names(); sink.events(); sink.take();
let discard = NullEventSink;

// Redaction (also for logs)
let clean: Cow<str> = redact_text("Authorization: Bearer abc.def.ghi"); // "Authorization: Bearer [REDACTED]"
```

Key types: `EventKind` (catalog; `name()`, `domain()`, `is_durable()`,
`is_live_detail()`), `EventEnvelope
{ version, cursor, scope, occurred_at, event }` (`decode()` rejects unknown versions
first), `Cursor(u64)` (`Cursor::ZERO`), `EventScope { workspace_id, session_id }`
(`global()`, `workspace(..)`, `session(ws, ses)`), `EventFilter { workspace_id,
session_id, kinds }`, `RetentionPolicy { max_events, max_age }`, `ReplayPage`,
`Subscription`, `SubscriptionItem { event: Option<EventEnvelope>, cursor }`, `EventSink`,
`EventError` (with `code() -> ServiceErrorCode`),
`LegacyImport`. Small payload enums: `Outcome`, `MessageRole`, `RiskLevel`,
`ApprovalScope`, `Verdict`, `ProcessStream`, `FileChange`, `SandboxLevel`,
`WorkspaceKind`, `DaemonStopReason`, `ExtensionKind`, `ToolDetailPart`,
`TodoStatus`, `SubagentStatus`, `QuestionStatus`, `NoticeLevel`, `LegacyRecord`,
`LegacyApprovalDecision`. Structured payloads: `TokenUsage`, `TodoPhase`,
`TodoItem`, `Question`, `QuestionOption`.

## Guarantees

- **One strictly increasing cursor.** Durable appends run in an immediate SQLite
  transaction (WAL, `synchronous=FULL`) under one lock; they get consecutive
  cursors starting at 1, are committed before `append` returns, and a failed append
  assigns nothing. Cursors never restart, even after retention removed everything.
- **No silent gaps.** Retention removes only a prefix of the log. Replaying or
  subscribing after a cursor whose successors were removed fails with
  `CursorExpired { requested, oldest_available }`; a cursor the log never assigned
  fails with `CursorAhead`.
  Age retention stops at the first fresh retained event, even when wall-clock
  timestamps run backwards; expired events after it remain until the leading
  history expires or count retention removes it.
- **Replay exactness.** `replay(filter, after, limit)` returns matching events with
  cursor `> after` in cursor order. `next_cursor` is where to resume; without
  `has_more` it is the latest cursor, so filtered readers skip ahead.
- **Subscriptions.** A subscription is registered at a live-from cursor under the
  log lock: durable history up to it is paged from disk, everything after it is
  offered to a bounded live queue (default 1024 events, at most 4 MiB). Delivery is
  in cursor order without duplicates or gaps. An item with `Some(event)` carries
  `event.cursor`; process it before acknowledging its durable cursor, never an
  ephemeral cursor. An item with `event: None` is a consumed watermark: every
  durable event through `item.cursor` was delivered earlier or filtered out;
  acknowledge it only after processing preceding items. Watermarks never
  overtake queued matching events, are coalesced in constant space for nonmatches,
  and are progress notifications, not periodic heartbeats. Publishers never block:
  a full event queue marks the subscriber lagged and drops its queue; the subscriber
  then catches up from disk after the last consumed cursor and rejoins. A successful
  legacy import also sends existing subscribers through disk catch-up before later
  live events, without increasing `Subscription::lag_count()` (which counts live
  queue overflows). If import retention removed unseen history, they report
  `CursorExpired` rather than skipping it. Dropping a subscription unregisters it.
- **Ephemeral events** (`agent.delta`, `agent.run_delta`, `process.output`, and
  the live details below) are never stored and take no cursor; their envelope
  carries the latest durable cursor. They reach live subscribers only, and are
  lost while a subscriber lags.
  The harness emits `agent.run_delta` (keyed by run id) for every run's text and
  `agent.delta` for root runs only, so a root run's text arrives as both.
- **Live details** (`EventKind::is_live_detail()`: `agent.thinking_delta`,
  `agent.usage`, `agent.todos`, `agent.subagent`, `agent.queue`,
  `agent.question`, `agent.notice`, `tool.detail`) are ephemeral events with the
  private content of a run, which the unencrypted log must not hold. A
  subscription withholds them unless `Subscription::with_live_details(readable)` was called, and then
  delivers one only if `readable()` holds at that moment. A detail queued before
  `readable` turned false is dropped. The daemon passes "the vault is unlocked".
- **Redaction and bounds.** Before storage or delivery every string in the payload
  goes through `redact_text` and is truncated to 16 KiB with a
  `[TRUNCATED: N bytes omitted]` marker. An identifier (payload or scope) that looks
  like a credential refuses the event (`SensitiveIdentifier`), since rewriting it
  would change what it names. Encoded events are limited to 256 KiB. `Debug` of an
  `EventKind` shows only redacted data.
  `NullEventSink` enforces the encoded-envelope limit conservatively by reserving
  space for the largest possible `u64` cursor, while still returning `Cursor::ZERO`.
  Oversized aggregate payloads fail before success is reported, even if their
  envelope would fit with a smaller cursor.
- **Closed, versioned wire format.** Unknown event types, unknown payload fields,
  and unknown envelope versions are rejected. Envelope version 2 (PR #40's `Event`
  record was version 1).
- **Schema safety.** A `schema_version` table records schema 2; newer or unknown
  schemas and non-event databases are refused untouched, before enabling WAL.
  PR #40's
  `events(workspace_id, sequence, session_id, body)` table is migrated in place in
  one transaction (rows imported in their original write order, then the old table
  is dropped); a corrupt row fails the migration and leaves the database unchanged.
  `import_legacy` imports a separate PR #40 file read-only, once (recorded in
  `event_migrations`), and only into an empty log. Already-imported or nonempty
  targets skip without opening or reading the legacy file. Import retention and
  its cursor boundary are committed with the imported rows, so the configured
  bound applies immediately. Symlinked database paths
  (including `-wal`/`-shm`/`-journal` sidecars) are refused.

## Migration of PR #40 records

Records with a faithful equivalent map onto it: `task_started` → `task.started`,
`task_finished` (succeeded/cancelled) → `task.completed`/`task.cancelled`,
`session_started` → `session.started`, `agent_started` → `agent.started` (no model),
`agent_finished` → `agent.finished`, `approval_resolved` (denied/expired) →
`approval.denied`/`approval.expired`, `process_finished` → `process.exited`,
`cleanup_started` → `cleanup.started`. Everything else becomes `legacy.v1`, which
preserves the original record (kind, subject id, outcome, decision, exit code)
instead of inventing fields v1 never captured. Imported events carry the import
time as `occurred_at` (v1 had no timestamps).

## Limitations

- Live delivery covers appends made through this process's `EventLog` handles
  (the daemon is the only writer); another process appending to the same file is
  seen by replay and catch-up, not live.
- Redaction is pattern based (provider token prefixes, JWTs, bearer/authorization
  credentials, PEM private keys, URL passwords, and values assigned to names such as
  `password`, `token`, `secret`, `key`). It errs toward redacting but cannot
  recognise arbitrary secrets; producers must still keep secret values out of
  events and reference secrets by handle.
  Authorization-header redaction accepts horizontal spaces/tabs and HTTP-token
  authentication schemes, including schemes such as `Api-Key`.
- The log is not encrypted at rest (spec §94 asks for encrypted audit history; that
  needs the vault and drive encryption).
- `occurred_at` is wall-clock time; ordering is defined by cursor only.
- The catalog's payload fields are a first contract; domain crates may need
  additional variants, which are added as new names (never by reusing one).
