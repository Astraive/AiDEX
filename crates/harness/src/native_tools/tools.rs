//! The harness-level tools as the broker runs them.
use super::{ExtTool, plan, specs};
use crate::NativeEngine;
use aidex_core::EntityId;
use aidex_policy::Action;
use aidex_tools::{
    ExecutionPermit, PlanParts, RiskProfile, Tool, ToolContext, ToolDescriptor, ToolError, ToolId,
    ToolOutput, ToolPlan,
};
use serde_json::{Value, json};
use std::sync::{Arc, OnceLock, Weak};

/// The tools a conversation has besides those of its workspace: web search and
/// fetch, skills, artifacts, plans, and MCP servers.
///
/// A broker is built with them before the engine that answers them exists, so
/// they are given to it first ([`Self::tools`], for
/// `BrokerBuilder::conversation_tools`) and the engine is made with the same
/// value ([`NativeEngine::with_broker`]). Until then every call of them fails.
#[derive(Clone, Default)]
pub struct ConversationTools {
    engine: Arc<OnceLock<Weak<NativeEngine>>>,
}

impl ConversationTools {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tools(&self) -> Result<Vec<Box<dyn Tool>>, ToolError> {
        ExtTool::ALL
            .into_iter()
            .map(|tool| {
                Ok(Box::new(ConversationTool {
                    engine: Arc::clone(&self.engine),
                    descriptor: descriptor(tool)?,
                    tool,
                }) as Box<dyn Tool>)
            })
            .collect()
    }

    /// Answer the tools with `engine` from now on. The first engine stays.
    pub(crate) fn bind(&self, engine: &Arc<NativeEngine>) {
        let _ = self.engine.set(Arc::downgrade(engine));
    }
}

struct ConversationTool {
    engine: Arc<OnceLock<Weak<NativeEngine>>>,
    descriptor: ToolDescriptor,
    tool: ExtTool,
}

fn descriptor(tool: ExtTool) -> Result<ToolDescriptor, ToolError> {
    let id = ToolId::new(tool.tool_id())?;
    let action = match tool {
        ExtTool::WebSearch | ExtTool::WebFetch => Action::NetworkRequest,
        ExtTool::Mcp => Action::McpCall,
        ExtTool::ArtifactCreate | ExtTool::ArtifactUpdate | ExtTool::PlanPropose => {
            Action::ArtifactCreate
        }
        // It only reads out what the user enabled; no other action comes closer.
        ExtTool::SkillLoad => Action::FsRead,
    };
    let (description, input_schema) = specs::all()
        .into_iter()
        .find(|spec| spec.name == id.model_name())
        .map(|spec| (spec.description, spec.parameters))
        .unwrap_or_else(|| {
            let schema = json!({"type": "object", "properties": {
                "server": {"type": "string"},
                "tool": {"type": "string"},
                "arguments": {"type": "object"}
            }, "required": ["server", "tool", "arguments"], "additionalProperties": false});
            ("Call a tool of an MCP server.".into(), schema)
        });
    Ok(ToolDescriptor {
        id,
        version: 1,
        description,
        input_schema,
        output_schema: json!({"type": "object", "properties": {
            "text": {"type": "string"}
        }, "required": ["text"], "additionalProperties": false}),
        risk: RiskProfile {
            base_risk: tool.risk(),
            network: matches!(tool, ExtTool::WebSearch | ExtTool::WebFetch | ExtTool::Mcp),
            ..RiskProfile::read_only(action)
        },
        capabilities: Vec::new(),
    })
}

impl ConversationTool {
    fn engine(&self) -> Result<Arc<NativeEngine>, ToolError> {
        self.engine
            .get()
            .and_then(Weak::upgrade)
            .ok_or_else(|| ToolError::Extension("no conversation can use this tool now".into()))
    }
}

impl Tool for ConversationTool {
    fn descriptor(&self) -> &ToolDescriptor {
        &self.descriptor
    }

    fn plan(&self, ctx: &ToolContext, input: Value) -> Result<ToolPlan, ToolError> {
        let (summary, facts) = plan::check(&**self.engine()?.extensions(), self.tool, &input)?;
        ToolPlan::new(
            ctx,
            &self.descriptor,
            PlanParts::new(input, summary).with_facts(facts),
        )
    }

    fn execute(
        &self,
        ctx: &ToolContext,
        plan: &ToolPlan,
        _permit: &ExecutionPermit,
    ) -> Result<ToolOutput, ToolError> {
        let engine = self.engine()?;
        let run = engine
            .calling_run(&ctx.call_id)
            .ok_or_else(|| ToolError::Extension("no run made this call".into()))?;
        let text = engine
            .run_extension(&run, self.tool, plan.input(), &ctx.cancel)
            .map_err(ToolError::Extension)?;
        Ok(ToolOutput {
            summary: format!("{} finished", self.descriptor.id),
            content: json!({ "text": text }),
            diff: None,
            changes: Vec::new(),
            warnings: Vec::new(),
        })
    }
}

/// The run whose call the broker works on now, by call id, and how many threads do: a
/// call can continue on another thread before the one that submitted it is done with it.
#[derive(Default)]
pub(crate) struct Calling(std::sync::Mutex<std::collections::HashMap<EntityId, (String, usize)>>);

impl Calling {
    /// Note that `run` makes the call `id` until every such note of it is dropped.
    pub(crate) fn enter(&self, id: &EntityId, run: &str) -> CallingGuard<'_> {
        crate::engine::relock(&self.0)
            .entry(id.clone())
            .or_insert_with(|| (run.to_owned(), 0))
            .1 += 1;
        CallingGuard {
            calling: self,
            id: id.clone(),
        }
    }

    pub(crate) fn run(&self, id: &EntityId) -> Option<String> {
        crate::engine::relock(&self.0)
            .get(id)
            .map(|(run, _)| run.clone())
    }
}

pub(crate) struct CallingGuard<'a> {
    calling: &'a Calling,
    id: EntityId,
}

impl Drop for CallingGuard<'_> {
    fn drop(&mut self) {
        let mut calling = crate::engine::relock(&self.calling.0);
        if let Some((_, threads)) = calling.get_mut(&self.id) {
            *threads -= 1;
            if *threads == 0 {
                calling.remove(&self.id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_that_continues_early_keeps_its_run() {
        let calling = Calling::default();
        let id = EntityId::new("call_1").unwrap();
        let submitting = calling.enter(&id, "run_1");
        let continuing = calling.enter(&id, "run_1");
        drop(submitting);
        assert_eq!(calling.run(&id).as_deref(), Some("run_1"));
        drop(continuing);
        assert_eq!(calling.run(&id), None);
    }
}
