//! Bounded, confined inspection explicitly requested by the desktop user.
use crate::NativeEngine;
use aidex_core::{EntityId, ServiceErrorCode};
use aidex_tools::{ToolError, ToolId};
use std::fmt;

/// Why an inspection gave no answer.
#[derive(Debug)]
pub struct InspectError {
    pub code: ServiceErrorCode,
    /// Stable reason, such as `invalid_input` or `not_a_repository`.
    pub reason: &'static str,
    pub message: String,
}

impl InspectError {
    fn new(code: ServiceErrorCode, reason: &'static str, message: impl ToString) -> Self {
        Self {
            code,
            reason,
            message: message.to_string(),
        }
    }
}

impl From<ToolError> for InspectError {
    fn from(error: ToolError) -> Self {
        Self::new(error.code(), error.reason(), error)
    }
}

impl fmt::Display for InspectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for InspectError {}

impl NativeEngine {
    /// Run a read-only built-in tool in `workspace` (default: the selected one).
    pub fn inspect(
        &self,
        workspace: Option<&str>,
        tool: &str,
        input: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let workspace = match workspace {
            Some(w) => EntityId::new(w).map_err(|e| e.to_string())?,
            None => {
                self.workspaces
                    .selected()
                    .map_err(|e| e.to_string())?
                    .ok_or("no workspace selected")?
                    .id
            }
        };
        self.inspect_in(&workspace, tool, input)
            .map_err(|e| e.to_string())
    }

    /// Run a read-only tool of the broker in `workspace`. It publishes no events.
    pub fn inspect_in(
        &self,
        workspace: &EntityId,
        tool: &str,
        input: serde_json::Value,
    ) -> Result<serde_json::Value, InspectError> {
        self.workspaces
            .handle(workspace)
            .map_err(|e| InspectError::new(e.code(), e.reason(), &e))?;
        let tool = ToolId::new(tool)
            .map_err(|e| InspectError::new(ServiceErrorCode::Internal, "io", e))?;
        Ok(self.broker.inspect(workspace, &tool, input)?.content)
    }
}
