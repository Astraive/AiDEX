//! `terminal.*` methods: the user's own shell in a workspace folder.
//!
//! A terminal is not a tool. Nothing is planned, judged or approved, and nothing is
//! confined, so only a client acting for the user calls these methods: no tool of an agent
//! leads here. Input and output pass through memory only. They are in no event, no log and
//! no error message.

use crate::{
    errors::{ErrorCode, RpcError},
    methods::policy::workspace_id,
    router::{Router, RouterError},
    rpc::{expect_no_params, parse_params, to_result},
    services::Services,
    stream::NotificationSink,
};
use aidex_core::EntityId;
use aidex_terminal::{Attachment, OpenRequest, Size, TerminalError, TerminalEvent, Terminals};
pub use aidex_terminal::{Exit, Status, TerminalInfo};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{sync::Arc, thread, time::Duration};

pub const OPEN: &str = "terminal.open";
pub const WRITE: &str = "terminal.write";
pub const RESIZE: &str = "terminal.resize";
pub const CLOSE: &str = "terminal.close";
pub const LIST: &str = "terminal.list";
pub const ATTACH: &str = "terminal.attach";
/// Stream notification with a piece of output ([`Output`]).
pub const OUTPUT_NOTIFICATION: &str = "terminal.output";
/// Last stream notification: the terminal has ended ([`Exited`]).
pub const EXITED_NOTIFICATION: &str = "terminal.exited";

/// The most bytes of one `terminal.write`.
const MAX_WRITE: usize = 256 * 1024;
/// How often a quiet stream checks whether its connection is still open.
const STREAM_POLL: Duration = Duration::from_millis(200);
/// Pause after a piece of output. What a busy program writes meanwhile comes as one piece,
/// and a client gets at most about 4 MiB a second.
const STREAM_PAUSE: Duration = Duration::from_millis(15);

/// Params of `terminal.open`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct OpenParams {
    /// Id or name; the selected workspace without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    pub cols: u16,
    pub rows: u16,
}

/// Params of `terminal.write`. The input is never part of `Debug` output.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteParams {
    terminal_id: EntityId,
    data: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResizeParams {
    terminal_id: EntityId,
    cols: u16,
    rows: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CloseParams {
    terminal_id: EntityId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AttachParams {
    terminal_id: EntityId,
    /// The `seq` of the last output the client has; 0 for all that is kept.
    #[serde(default)]
    after: u64,
}

/// Result of `terminal.list`, in the order the terminals were opened.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TerminalList {
    pub terminals: Vec<TerminalInfo>,
}

/// Result of `terminal.close`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Closed {
    pub terminal_id: EntityId,
}

/// Initial result of `terminal.attach`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Attached {
    pub terminal: TerminalInfo,
    /// Output up to this place was written before the client attached.
    pub seq: u64,
}

/// Data of `terminal.output`: the output after the place `from`, up to `seq`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub from: u64,
    pub seq: u64,
    pub data: String,
}

/// Data of `terminal.exited`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Exited {
    pub seq: u64,
    pub exit: Exit,
}

impl From<TerminalError> for RpcError {
    fn from(error: TerminalError) -> Self {
        Self::service(error.code(), error.to_string()).with_data(json!({"reason": error.reason()}))
    }
}

fn open(services: &Services, params: &OpenParams) -> Result<TerminalInfo, RpcError> {
    let size = Size::new(params.cols, params.rows)?;
    let workspace_id = workspace_id(services, params.workspace_id.as_deref())?;
    let workspace = services
        .workspaces()
        .handle(&workspace_id)
        .map_err(|error| {
            RpcError::service(error.code(), error.to_string())
                .with_data(json!({"reason": error.reason()}))
        })?;
    let request = OpenRequest {
        workspace_id,
        folder: workspace.root().display_root(),
        size,
    };
    // An emergency stop first takes effect and then ends every terminal, so one that is
    // opened at the same moment is either refused here or ended there.
    let allowed = || match services.broker().emergency_reason() {
        None => Ok(()),
        Some(reason) => Err(RpcError::new(
            ErrorCode::PolicyDenied,
            format!("an emergency stop is in effect ({reason}); resume operations first"),
        )
        .with_data(json!({"reason": "emergency_stop"}))),
    };
    terminals(services).open(request, allowed)
}

fn terminals(services: &Services) -> &Terminals {
    services.domains().terminal.terminals()
}

pub(crate) fn register(router: &mut Router, services: &Arc<Services>) -> Result<(), RouterError> {
    let shared = Arc::clone(services);
    router.register(OPEN, move |_context, params| {
        to_result(&open(&shared, &parse_params(params)?)?)
    })?;

    let shared = Arc::clone(services);
    router.register(WRITE, move |_context, params| {
        let params: WriteParams = parse_params(params)?;
        if params.data.len() > MAX_WRITE {
            return Err(RpcError::invalid_params(format!(
                "data: at most {} KiB at once",
                MAX_WRITE / 1024
            )));
        }
        terminals(&shared).write(&params.terminal_id, &params.data)?;
        Ok(json!({}))
    })?;

    let shared = Arc::clone(services);
    router.register(RESIZE, move |_context, params| {
        let params: ResizeParams = parse_params(params)?;
        let size = Size::new(params.cols, params.rows)?;
        to_result(&terminals(&shared).resize(&params.terminal_id, size)?)
    })?;

    let shared = Arc::clone(services);
    router.register(CLOSE, move |_context, params| {
        let CloseParams { terminal_id } = parse_params(params)?;
        terminals(&shared).close(&terminal_id)?;
        to_result(&Closed { terminal_id })
    })?;

    let shared = Arc::clone(services);
    router.register_passive(LIST, move |_context, params| {
        expect_no_params(&params)?;
        to_result(&TerminalList {
            terminals: terminals(&shared).list(),
        })
    })?;

    let shared = Arc::clone(services);
    router.register_stream(ATTACH, move |_context, params, sink| {
        let params: AttachParams = parse_params(params)?;
        let (terminal, attachment) =
            terminals(&shared).attach(&params.terminal_id, params.after)?;
        let seq = attachment.replayed();
        thread::Builder::new()
            .name("aidexd-terminal-stream".into())
            .spawn(move || pump(attachment, &sink))
            .map_err(|error| {
                RpcError::internal(format!("cannot start terminal stream: {error}"))
            })?;
        to_result(&Attached { terminal, seq })
    })
}

/// Send what the terminal writes until it has ended or the client is gone.
fn pump(mut attachment: Attachment, sink: &NotificationSink) {
    while !sink.is_closed() && !attachment.is_over() {
        let sent = match attachment.next(STREAM_POLL) {
            None => continue,
            Some(TerminalEvent::Output { from, seq, data }) => {
                sink.notify(OUTPUT_NOTIFICATION, json!(Output { from, seq, data }))
            }
            Some(TerminalEvent::Exited { seq, exit }) => {
                sink.notify(EXITED_NOTIFICATION, json!(Exited { seq, exit }))
            }
        };
        if sent.is_err() {
            return;
        }
        thread::sleep(STREAM_PAUSE);
    }
}
