//! Read-only views of a workspace for the local user, and the sweep of scratch folders.

use std::{path::PathBuf, sync::Arc};

use aidex_core::EntityId;
use aidex_events::{EventSink, NullEventSink};
use aidex_sandbox::SandboxLevel;
use aidex_tools::{
    ExecutionPermit, PermitIssuer, ProcessLauncher, ToolContext, ToolError, ToolId, ToolOutput,
};

use super::Broker;
use crate::{
    launcher::LaunchGrant,
    scratch::{ScratchSweep, leftovers},
};

impl Broker {
    /// Run the read-only tool `tool` for the local user looking at `workspace_id`. It is
    /// no call of an agent: nothing is recorded, and a tool that could change something
    /// or reach the network is refused. It works during an emergency stop.
    pub fn inspect(
        &self,
        workspace_id: &EntityId,
        tool: &ToolId,
        input: serde_json::Value,
    ) -> Result<ToolOutput, ToolError> {
        let descriptor = self
            .registry
            .descriptor(tool)
            .filter(|_| !self.only_conversations.contains(tool))
            .ok_or_else(|| ToolError::UnknownTool(tool.to_string()))?;
        if !descriptor.risk.is_read_only() {
            return Err(ToolError::PermitRejected(
                "only read-only tools show a workspace".into(),
            ));
        }
        let unavailable = |error: String| ToolError::Io {
            context: "the workspace cannot be shown".into(),
            source: std::io::Error::other(error),
        };
        let workspace = self
            .workspaces
            .resolve(workspace_id)
            .map_err(|error| unavailable(error.to_string()))?;
        let id = |result: Result<EntityId, aidex_core::IdError>| {
            result.map_err(|error| unavailable(error.to_string()))
        };
        let events: Arc<dyn EventSink> = Arc::new(NullEventSink);
        let launcher: Arc<dyn ProcessLauncher> = self.views.clone();
        let ctx = ToolContext::new(
            id(EntityId::new("desktop_inspection"))?,
            workspace.id.clone(),
            id(EntityId::generate("call"))?,
            Arc::new(workspace.root),
            Arc::clone(&events),
        )
        .with_launcher(launcher);
        let plan = self.registry.plan(&ctx, tool, input)?;
        let _permit = self.views.permit(
            plan.fingerprint(),
            LaunchGrant {
                session_id: plan.session_id().clone(),
                workspace_id: plan.workspace_id().clone(),
                level: SandboxLevel::Brokered,
                secrets: Vec::new(),
                conversation: true,
                events,
            },
        );
        self.registry.execute(
            &ctx,
            &plan,
            ExecutionPermit::for_plan(&plan, PermitIssuer::ReadOnly),
        )
    }

    /// Start removing the process scratch folders an earlier run left behind (it was
    /// killed, or the drive was pulled), and everything in the folders `earlier`, where
    /// earlier versions kept theirs. Call it only once this process is the drive's only
    /// daemon and no tool is running. What is listed now is removed in the background,
    /// until the result is dropped.
    pub fn sweep_scratch(&self, earlier: &[PathBuf]) -> ScratchSweep {
        ScratchSweep::start(leftovers(self.launcher.scratch_root(), earlier))
    }
}
