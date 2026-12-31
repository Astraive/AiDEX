//! One authenticated daemon connection per drive, reused across calls.
//!
//! Calls on a connection are sequential (the daemon handles one request at a time per
//! connection), so the slot is a mutex. A connection idle for longer than
//! [`HEALTH_CHECK_AFTER`] is checked with an idempotent `daemon.ping` before reuse; a
//! failed check reconnects before the real call is sent. A call that fails at the
//! connection level drops the connection, and the next call reconnects. A failed call
//! is never re-sent, so no request can run twice.
//!
//! The methods in [`LONG_CALLS`] can run for minutes, or must not wait. [`call_long`] sends each on a
//! connection of its own with that method's limit, so they never hold the shared slot
//! (every other screen, and the call that cancels them, would wait behind them) and never
//! hit its 60 s limit, which would drop the shared connection and report a failure for an
//! operation the daemon still finishes.

use crate::error::{kind, BridgeError};
use aidex_core::ServiceErrorCode;
use aidexd::{
    client::{DEFAULT_CALL_TIMEOUT, UPDATE_CALL_TIMEOUT},
    Client, ClientInfo,
};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

/// Client name presented in the daemon handshake.
pub const CLIENT_NAME: &str = "aidex-desktop";
/// Reused connections idle this long are pinged before the next call.
pub const HEALTH_CHECK_AFTER: Duration = Duration::from_secs(5);
const PING_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_METHOD_LEN: usize = 128;
/// Time a local inference operation is given, the same as in the CLI: copying and hashing
/// a model of many GB on a slow USB drive can take more than an hour.
const INFERENCE_CALL_TIMEOUT: Duration = Duration::from_secs(4 * 60 * 60);
/// Time an MCP server is given to start. The daemon allows 60 s for `initialize` and 30 s per
/// `tools/list` request, besides stopping the previous process, launching the new one, and
/// waiting for a start already under way.
const MCP_CALL_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// Time a fetch or push is given. The daemon ends the transfer itself after 10 minutes and
/// runs a few short checks around it.
const TRANSFER_CALL_TIMEOUT: Duration = Duration::from_secs(12 * 60);
/// Time an emergency stop is given, on a connection of its own so it never waits behind the
/// call the shared connection is busy with.
const STOP_CALL_TIMEOUT: Duration = Duration::from_secs(60);
/// Time closing a terminal is given. Programs in it that do not end hold the answer up for
/// some seconds, and what is typed into other terminals must not wait for them.
const CLOSE_CALL_TIMEOUT: Duration = Duration::from_secs(60);
/// Time one page of a search through every history is given: a slow drive may need
/// longer than the shared connection's limit, and must not hold other calls up.
const SEARCH_CALL_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// Methods [`call_long`] accepts, each with the time it is given. The updates verify, stage,
/// hash, and self-test a whole bundle; the inference methods copy or hash whole models; the
/// MCP methods start a server and list its tools before they answer; a fetch or push sends
/// or receives commits over the network; a search opens history after history; closing a
/// terminal waits for the programs in it; an emergency stop must not queue.
/// `LONG_RPC_METHODS` in `packages/client/src/rpc.ts` lists the same methods.
const LONG_CALLS: &[(&str, Duration)] = &[
    ("update.check", UPDATE_CALL_TIMEOUT),
    ("update.apply", UPDATE_CALL_TIMEOUT),
    ("update.rollback", UPDATE_CALL_TIMEOUT),
    ("inference.catalog", INFERENCE_CALL_TIMEOUT),
    ("inference.import", INFERENCE_CALL_TIMEOUT),
    ("inference.model.remove", INFERENCE_CALL_TIMEOUT),
    ("inference.runtime.install", INFERENCE_CALL_TIMEOUT),
    ("inference.start", INFERENCE_CALL_TIMEOUT),
    ("mcp.start", MCP_CALL_TIMEOUT),
    ("mcp.restart", MCP_CALL_TIMEOUT),
    ("mcp.tools", MCP_CALL_TIMEOUT),
    ("scm.fetch", TRANSFER_CALL_TIMEOUT),
    ("scm.push", TRANSFER_CALL_TIMEOUT),
    ("emergency.stop", STOP_CALL_TIMEOUT),
    ("conversation.search", SEARCH_CALL_TIMEOUT),
    ("terminal.close", CLOSE_CALL_TIMEOUT),
];

struct Live {
    root: PathBuf,
    client: Client,
    last_used: Instant,
}

/// The shared call connection.
pub struct Connection {
    slot: Mutex<Option<Live>>,
    call_timeout: Duration,
}

impl Default for Connection {
    fn default() -> Self {
        Self {
            slot: Mutex::new(None),
            call_timeout: DEFAULT_CALL_TIMEOUT,
        }
    }
}

impl Connection {
    /// A connection whose calls wait `call_timeout` (tests use a short one).
    #[cfg(test)]
    pub fn with_call_timeout(call_timeout: Duration) -> Self {
        Self {
            call_timeout,
            ..Self::default()
        }
    }

    /// Call `method` on the daemon serving `root`.
    pub fn call(&self, root: &Path, method: &str, params: Value) -> Result<Value, BridgeError> {
        validate_method(method)?;
        let mut slot = self
            .slot
            .lock()
            .map_err(|_| BridgeError::internal("daemon connection lock poisoned"))?;
        if slot.as_ref().is_some_and(|live| live.root != root) {
            *slot = None;
        }
        if let Some(live) = slot.as_mut() {
            if live.last_used.elapsed() >= HEALTH_CHECK_AFTER
                && live
                    .client
                    .call_with_timeout("daemon.ping", Value::Null, PING_TIMEOUT)
                    .is_err()
            {
                *slot = None;
            }
        }
        if slot.is_none() {
            *slot = Some(Live {
                root: root.to_path_buf(),
                client: connect(root)?,
                last_used: Instant::now(),
            });
        }
        let Some(live) = slot.as_mut() else {
            return Err(BridgeError::internal("daemon connection unavailable"));
        };
        let outcome = live
            .client
            .call_with_timeout(method, params, self.call_timeout)
            .map_err(BridgeError::from);
        live.last_used = Instant::now();
        if outcome
            .as_ref()
            .is_err_and(BridgeError::is_connection_failure)
        {
            *slot = None;
        }
        outcome
    }

    /// Drop the cached connection (drive changed, daemon stopped, app exiting).
    pub fn disconnect(&self) {
        if let Ok(mut slot) = self.slot.lock() {
            *slot = None;
        }
    }

    /// Whether a connection is currently cached.
    #[cfg(test)]
    pub fn is_connected(&self) -> bool {
        self.slot.lock().is_ok_and(|slot| slot.is_some())
    }
}

/// Call one of [`LONG_CALLS`] on the daemon serving `root`, on a connection of its own that
/// waits up to that method's limit and is closed afterwards. Any other method is refused: it
/// belongs on the shared connection ([`Connection::call`]).
pub fn call_long(root: &Path, method: &str, params: Value) -> Result<Value, BridgeError> {
    let Some((_, timeout)) = LONG_CALLS.iter().find(|(name, _)| *name == method) else {
        return Err(BridgeError::new(
            ServiceErrorCode::InvalidArgument,
            kind::INVALID_METHOD,
            format!("`{method}` is not a long-running method; call it with `rpc_call`"),
        ));
    };
    call_dedicated(root, method, params, *timeout)
}

/// Send one call on a new connection that is dropped afterwards. The shared slot is never
/// touched, so other calls keep flowing while it runs.
pub(crate) fn call_dedicated(
    root: &Path,
    method: &str,
    params: Value,
    timeout: Duration,
) -> Result<Value, BridgeError> {
    validate_method(method)?;
    connect(root)?
        .call_with_timeout(method, params, timeout)
        .map_err(BridgeError::from)
}

/// Open a new authenticated connection to the daemon serving `root`.
pub fn connect(root: &Path) -> Result<Client, BridgeError> {
    Client::connect_with(
        root,
        ClientInfo::new(CLIENT_NAME, env!("CARGO_PKG_VERSION")),
    )
    .map_err(BridgeError::from)
}

/// Accept `<domain>.<verb>` names the UI may call. `aidex.*` methods (handshake,
/// unsubscribe) belong to the client and would desynchronize it.
pub fn validate_method(method: &str) -> Result<(), BridgeError> {
    let well_formed = !method.is_empty()
        && method.len() <= MAX_METHOD_LEN
        && method.contains('.')
        && !method.starts_with('.')
        && !method.ends_with('.')
        && method.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'_')
        });
    if !well_formed {
        return Err(BridgeError::new(
            ServiceErrorCode::InvalidArgument,
            kind::INVALID_METHOD,
            format!("`{method}` is not a valid daemon method name"),
        ));
    }
    if method.starts_with("aidex.") {
        return Err(BridgeError::new(
            ServiceErrorCode::InvalidArgument,
            kind::INVALID_METHOD,
            format!("`{method}` is reserved for the connection itself"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_names_must_be_domain_verbs_outside_the_reserved_namespace() {
        for valid in [
            "daemon.status",
            "events.replay",
            "vault.status",
            "sessions.list_recent",
        ] {
            assert!(validate_method(valid).is_ok(), "{valid}");
        }
        for invalid in [
            "",
            "status",
            ".status",
            "daemon.",
            "Daemon.Status",
            "daemon status",
            "aidex.handshake",
            "aidex.unsubscribe",
            &"a.".repeat(100),
        ] {
            let error = validate_method(invalid).unwrap_err();
            assert_eq!(error.kind, kind::INVALID_METHOD, "{invalid}");
            assert_eq!(error.code, "invalid_argument");
        }
    }

    #[test]
    fn long_calls_accept_only_the_long_running_operations() {
        let root = tempfile::tempdir().unwrap();
        for method in [
            "daemon.status",
            "update.status",
            "vault.lock",
            "update.apply.extra",
            // What follows or stops a long call must stay on the shared connection.
            "inference.status",
            "inference.stop",
            "inference.cancel",
            "mcp.list",
            "mcp.stop",
        ] {
            let error = call_long(root.path(), method, Value::Null).unwrap_err();
            assert_eq!(error.kind, kind::INVALID_METHOD, "{method}");
            assert_eq!(error.code, "invalid_argument");
        }
        // Allowed methods get as far as connecting (no daemon runs here).
        for method in [
            "update.check",
            "update.apply",
            "update.rollback",
            "inference.catalog",
            "inference.import",
            "inference.model.remove",
            "inference.runtime.install",
            "inference.start",
            "mcp.start",
            "mcp.restart",
            "mcp.tools",
            "emergency.stop",
            "terminal.close",
        ] {
            let error = call_long(root.path(), method, Value::Null).unwrap_err();
            assert_eq!(error.kind, kind::DAEMON_UNAVAILABLE, "{method}");
        }
    }

    #[test]
    fn calls_without_a_daemon_report_unavailable_and_cache_nothing() {
        let root = tempfile::tempdir().unwrap();
        let connection = Connection::default();
        let error = connection
            .call(root.path(), "daemon.status", Value::Null)
            .unwrap_err();
        assert_eq!(error.kind, kind::DAEMON_UNAVAILABLE);
        assert_eq!(error.code, "unavailable");
        assert!(!connection.is_connected());
    }
}
