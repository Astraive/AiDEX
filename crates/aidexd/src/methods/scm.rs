//! `scm.*` methods: source control in a workspace.
//!
//! Params are `workspace_id` (default: the selected workspace) and the input of the tool
//! of the same name, which validates it.

use std::sync::Arc;

use serde_json::{Map, Value, json};

use crate::{
    errors::RpcError,
    methods::policy::workspace_id,
    router::{CallContext, Router, RouterError},
    rpc::{parse_params, to_result},
    services::{Services, scm},
};
use aidex_core::EntityId;

/// Methods that only read.
const READS: [&str; 3] = ["scm.status", "scm.branches", "scm.push_preview"];
/// Methods that change the index, a branch, or the working tree.
const CHANGES: [&str; 5] = [
    "scm.stage",
    "scm.unstage",
    "scm.commit",
    "scm.switch",
    "scm.create_branch",
];
/// Methods that contact a remote.
const TRANSFERS: [&str; 2] = ["scm.fetch", "scm.push"];

/// The workspace of a call and the input for its tool.
fn split(services: &Services, params: Value) -> Result<(EntityId, Value), RpcError> {
    let mut input = match params {
        Value::Null => Map::new(),
        Value::Object(input) => input,
        _ => return Err(RpcError::invalid_params("params must be an object")),
    };
    let workspace = match input.remove("workspace_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(id)) => Some(id),
        Some(_) => return Err(RpcError::invalid_params("workspace_id must be a string")),
    };
    let workspace = workspace_id(services, workspace.as_deref())?;
    Ok((workspace, Value::Object(input)))
}

fn is_turn(input: &Value) -> bool {
    input.pointer("/target/kind") == Some(&json!("turn"))
}

type Run = fn(&Services, EntityId, &str, Value) -> Result<Value, RpcError>;

fn diff(
    services: &Services,
    workspace: EntityId,
    tool: &str,
    input: Value,
) -> Result<Value, RpcError> {
    if is_turn(&input) {
        return to_result(&scm::turn_diff(services, &workspace, parse_params(input)?)?);
    }
    scm::read(services, workspace, tool, input)
}

fn diff_file(
    services: &Services,
    workspace: EntityId,
    tool: &str,
    input: Value,
) -> Result<Value, RpcError> {
    if is_turn(&input) {
        return to_result(&scm::turn_file(services, &workspace, parse_params(input)?)?);
    }
    scm::read(services, workspace, tool, input)
}

pub(crate) fn register(router: &mut Router, services: &Arc<Services>) -> Result<(), RouterError> {
    let handler = |method: &'static str, run: Run| {
        let shared = Arc::clone(services);
        move |_: &CallContext, params: Value| {
            let (workspace, input) = split(&shared, params)?;
            run(&shared, workspace, method, input)
        }
    };
    // Clients refresh these in the background.
    router.register_passive("scm.diff", handler("scm.diff", diff))?;
    router.register_passive("scm.diff_file", handler("scm.diff_file", diff_file))?;
    for method in READS {
        router.register_passive(method, handler(method, scm::read))?;
    }
    for method in CHANGES {
        router.register(method, handler(method, scm::change))?;
    }
    for method in TRANSFERS {
        router.register(method, handler(method, scm::transfer))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
