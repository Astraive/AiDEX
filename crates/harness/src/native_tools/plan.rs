//! Planning a harness-level call: its arguments are checked, and what the
//! policy needs to know about it is worked out. The broker judges the plan.
use super::ExtTool;
use crate::extensions::Extensions;
use aidex_native_sessions::ArtifactKind;
use aidex_policy::classify_network;
use aidex_tools::{InputError, NetworkFacts, PlanFacts, ToolError};
use serde::Deserialize;
use serde_json::Value;

/// What saving an artifact or a plan is called.
const SAVE_ARTIFACT: &str = "save a conversation artifact";

/// Longest search query.
const MAX_QUERY: usize = 512;
/// Longest URL accepted from the model.
const MAX_URL: usize = 8 * 1024;
/// Largest artifact or plan the model may write in one call (1 MiB).
pub(crate) const MAX_ARTIFACT_CONTENT: usize = 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SearchArgs {
    pub query: String,
    #[serde(default)]
    pub max_results: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FetchArgs {
    pub url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SkillArgs {
    pub name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateArgs {
    pub name: String,
    pub kind: ArtifactKind,
    #[serde(default)]
    pub mime: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    pub content: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UpdateArgs {
    pub id: String,
    pub content: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlanArgs {
    pub title: String,
    pub markdown: String,
}

/// What an MCP call sends, and where.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct McpArgs {
    pub server: String,
    pub tool: String,
    pub arguments: Value,
}

/// Input the model can correct.
fn invalid(message: impl Into<String>) -> ToolError {
    ToolError::InvalidInput {
        field: String::new(),
        reason: InputError::InvalidValue,
        message: message.into(),
    }
}

fn parse<T: for<'de> Deserialize<'de>>(input: &Value, tool: &str) -> Result<T, ToolError> {
    serde_json::from_value(input.clone()).map_err(|_| {
        invalid(format!(
            "invalid arguments for {tool}; check the tool schema"
        ))
    })
}

/// Host and port of an http(s) URL, for the policy check.
pub(crate) fn url_target(text: &str) -> Result<(String, u16), String> {
    if text.len() > MAX_URL {
        return Err("the URL is too long".into());
    }
    let url = url::Url::parse(text.trim()).map_err(|_| "the URL is not valid".to_string())?;
    if !matches!(url.scheme(), "https" | "http") {
        return Err("only http(s) URLs can be fetched".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("URLs with embedded credentials are refused.".into());
    }
    let host = url
        .host_str()
        .ok_or_else(|| "the URL has no host".to_string())?
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    let port = url
        .port_or_known_default()
        .ok_or_else(|| "the URL has no port".to_string())?;
    Ok((host, port))
}

/// Facts of a request to `host:port`, which the policy judges.
fn reaches(host: &str, port: u16) -> Result<PlanFacts, ToolError> {
    let target = classify_network(host, port)
        .map_err(|error| invalid(format!("the destination cannot be classified: {error}")))?;
    Ok(PlanFacts {
        network: Some(NetworkFacts {
            targets: vec![target],
            unresolved: Vec::new(),
        }),
        ..PlanFacts::default()
    })
}

fn bounded_content(content: &str) -> Result<PlanFacts, ToolError> {
    if content.len() > MAX_ARTIFACT_CONTENT {
        return Err(invalid(format!(
            "the content is larger than {MAX_ARTIFACT_CONTENT} bytes"
        )));
    }
    Ok(PlanFacts::default())
}

/// Check a call of `tool`: what it is about to do in one line, and what the policy needs
/// to know about it. Nothing is sent or saved.
pub(super) fn check(
    extensions: &dyn Extensions,
    tool: ExtTool,
    input: &Value,
) -> Result<(String, PlanFacts), ToolError> {
    match tool {
        ExtTool::WebSearch => {
            let args: SearchArgs = parse(input, "web_search")?;
            let query = args.query.trim();
            if query.is_empty() || query.chars().count() > MAX_QUERY {
                return Err(invalid(format!(
                    "the query must be 1-{MAX_QUERY} characters"
                )));
            }
            if args.max_results.is_some_and(|n| !(1..=10).contains(&n)) {
                return Err(invalid("max_results must be 1-10"));
            }
            let web = extensions.web();
            let (host, port) = web
                .search_target
                .clone()
                .ok_or_else(|| ToolError::Extension("web search is not configured".into()))?;
            let summary = format!("search the web with {}", web.provider);
            Ok((summary, reaches(&host, port)?))
        }
        ExtTool::WebFetch => {
            let args: FetchArgs = parse(input, "web_fetch")?;
            let (host, port) = url_target(&args.url).map_err(invalid)?;
            Ok((format!("fetch a web page at {host}"), reaches(&host, port)?))
        }
        ExtTool::SkillLoad => {
            let args: SkillArgs = parse(input, "skill_load")?;
            let name = args.name.trim();
            if name.is_empty() {
                return Err(invalid("a skill name is required"));
            }
            Ok((format!("load the skill {name}"), PlanFacts::default()))
        }
        ExtTool::ArtifactCreate => {
            let args: CreateArgs = parse(input, "artifact_create")?;
            if matches!(args.kind, ArtifactKind::Plan | ArtifactKind::WebPage) {
                return Err(invalid(
                    "use plan_propose for plans; web_page artifacts come from web_fetch",
                ));
            }
            Ok((SAVE_ARTIFACT.into(), bounded_content(&args.content)?))
        }
        ExtTool::ArtifactUpdate => {
            let args: UpdateArgs = parse(input, "artifact_update")?;
            Ok((SAVE_ARTIFACT.into(), bounded_content(&args.content)?))
        }
        ExtTool::PlanPropose => {
            let args: PlanArgs = parse(input, "plan_propose")?;
            if args.title.trim().is_empty() || args.title.len() > 200 {
                return Err(invalid("the plan title must be 1-200 bytes"));
            }
            Ok((SAVE_ARTIFACT.into(), bounded_content(&args.markdown)?))
        }
        ExtTool::Mcp => {
            let args: McpArgs = parse(input, "mcp.call")?;
            if !args.arguments.is_object() {
                return Err(invalid("MCP tool arguments must be a JSON object"));
            }
            Ok((
                format!("call MCP tool {} on {}", args.tool, args.server),
                PlanFacts::default(),
            ))
        }
    }
}
