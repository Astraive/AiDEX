//! Bounded, confined inspection explicitly requested by the desktop user.
use crate::{NativeEngine, launcher::NativeLauncher};
use aidex_core::{EntityId, ServiceErrorCode};
use aidex_tools::{ExecutionPermit, PermitIssuer, ToolContext, ToolError, ToolId, ToolRegistry};
use std::{fmt, sync::Arc};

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
                self.broker
                    .workspaces
                    .selected()
                    .map_err(|e| e.to_string())?
                    .ok_or("no workspace selected")?
                    .id
            }
        };
        self.inspect_with(&self.broker.tools, workspace, tool, input)
            .map_err(|e| e.to_string())
    }

    /// Run a read-only tool of `tools` in `workspace`. It publishes no events.
    pub fn inspect_with(
        &self,
        tools: &ToolRegistry,
        workspace: EntityId,
        tool: &str,
        input: serde_json::Value,
    ) -> Result<serde_json::Value, InspectError> {
        let internal =
            |error: &dyn fmt::Display| InspectError::new(ServiceErrorCode::Internal, "io", error);
        let handle = self
            .broker
            .workspaces
            .handle(&workspace)
            .map_err(|e| InspectError::new(e.code(), e.reason(), &e))?;
        let call = EntityId::generate("call").map_err(|e| internal(&e))?;
        let context = ToolContext::new(
            EntityId::new("desktop_inspection").map_err(|e| internal(&e))?,
            workspace,
            call.clone(),
            Arc::new(handle.root().clone()),
            Arc::new(aidex_events::NullEventSink),
        );
        let refused = |message| InspectError::new(ServiceErrorCode::Internal, "io", message);
        let tool = ToolId::new(tool).map_err(|e| internal(&e))?;
        let descriptor = tools
            .descriptor(&tool)
            .ok_or_else(|| refused("unknown inspection tool"))?;
        if !descriptor.risk.is_read_only() {
            return Err(refused("desktop inspection accepts read-only tools only"));
        }
        let plan = tools.plan(&context, &tool, input)?;
        let scratch = self
            .broker
            .workspaces
            .paths()
            .sessions()
            .join("inspection-processes");
        // Desktop inspection publishes no process events.
        let launcher = Arc::new(NativeLauncher::new(
            self.broker.sandbox.clone(),
            scratch.clone(),
            plan.fingerprint(),
            aidex_sandbox::SandboxLevel::Brokered,
            Arc::clone(&context.events),
            context.scope(),
        ));
        let context = context.with_launcher(launcher);
        let output = tools.execute(
            &context,
            &plan,
            ExecutionPermit::for_plan(&plan, PermitIssuer::ReadOnly),
        );
        // The launcher made this for the processes of this one call.
        let _ = std::fs::remove_dir_all(scratch.join(call.as_str()));
        Ok(output?.content)
    }
}
