use aidex_native_sessions::{Mode, PermissionMode};
use aidex_providers::CostHint;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Driver {
    Codex,
    ClaudeCode,
    Cursor,
    Grok,
    Opencode,
    Antigravity,
    Pi,
    Muse,
    Acp,
    Omp,
}
impl Driver {
    pub const ALL: [Self; 10] = [
        Self::Codex,
        Self::ClaudeCode,
        Self::Cursor,
        Self::Grok,
        Self::Opencode,
        Self::Antigravity,
        Self::Pi,
        Self::Muse,
        Self::Acp,
        Self::Omp,
    ];
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[derive(Default)]
pub enum RuntimeAuth {
    #[default]
    None,
    Vault {
        secret_name: String,
        env_name: String,
    },
    CodexOauth {
        provider_id: String,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeConfig {
    pub id: String,
    pub driver: Driver,
    /// OMP may leave it out, and then gets the one that came with AiDEX.
    #[serde(default)]
    pub executable: String,
    #[serde(default)]
    pub argv: Vec<String>,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default = "enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub auth: RuntimeAuth,
}
fn enabled() -> bool {
    true
}
#[derive(Clone, Debug, Serialize)]
pub struct DriverInfo {
    pub driver: Driver,
    pub name: String,
    pub protocol: String,
    pub command: Vec<String>,
    pub package: Option<String>,
    pub modes: Vec<Mode>,
    pub permission_modes: Vec<PermissionMode>,
    pub limitations: Vec<String>,
    pub auth_methods: Vec<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct RuntimeHealth {
    pub id: String,
    pub installed: bool,
    pub protocol_ready: bool,
    pub authenticated: bool,
    pub status: String,
    /// Where the program was found; `None` when it was looked for in vain.
    pub executable_source: Option<crate::ExecutableSource>,
    /// The version OMP says it is. `None` for every other driver, and for an
    /// OMP that was not started to ask it.
    pub version: Option<String>,
    /// Whether AiDEX is tested with that version. Any other one runs too.
    pub compatibility: Option<crate::OmpCompatibility>,
    /// The version of OMP that AiDEX is tested with.
    pub tested_version: Option<String>,
    /// Why the program is not started, in words for a person.
    pub problem: Option<String>,
    pub limitations: Vec<String>,
}
/// A model a runtime can use, and what the runtime says about it. A fact it does
/// not state is left out: it is not known then, rather than missing or none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RuntimeModel {
    pub id: String,
    pub name: String,
    /// Tokens the model reads at most, and tokens it writes at most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u64>,
    /// Whether it reads images.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    /// Whether it can think before it answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<bool>,
    /// The thinking levels it has, lowest first; empty when it has none, or
    /// the runtime does not name them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<String>,
    /// In US dollars.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<CostHint>,
}
impl RuntimeModel {
    /// The facts in a model as Pi and OMP list it.
    pub(crate) fn listed(id: String, model: &Value) -> Self {
        const MOST_EFFORTS: usize = 16;
        let limit = |name: &str| model[name].as_u64().filter(|limit| *limit > 0);
        let list = |list: &Value| -> Option<Vec<String>> {
            let list = list.as_array()?.iter().filter_map(Value::as_str);
            Some(list.map(str::to_owned).collect())
        };
        let mut efforts = list(&model["thinking"]["efforts"]).unwrap_or_default();
        efforts.truncate(MOST_EFFORTS);
        if !efforts.is_empty() {
            // Any of them can be left off.
            efforts.insert(0, "off".into());
        }
        let price = |name: &str| {
            let price = model["cost"][name].as_f64();
            price.filter(|price| price.is_finite() && *price >= 0.0)
        };
        // A model with no price can be free, part of a plan, or unknown.
        let cost = price("input")
            .zip(price("output"))
            .filter(|(input, output)| *input > 0.0 || *output > 0.0)
            .map(|(input_per_million, output_per_million)| CostHint {
                input_per_million,
                output_per_million,
            });
        Self {
            name: model["name"].as_str().unwrap_or(&id).into(),
            id,
            context_window: limit("contextWindow"),
            max_output_tokens: limit("maxTokens"),
            images: list(&model["input"]).map(|input| input.iter().any(|kind| kind == "image")),
            reasoning: model["reasoning"].as_bool(),
            efforts,
            cost,
        }
    }
}
impl Driver {
    pub(crate) fn info(self) -> DriverInfo {
        let (name, protocol, args, package) = match self {
            Self::Codex => (
                "Codex",
                "codex_app_server",
                vec!["app-server"],
                Some("@openai/codex"),
            ),
            Self::ClaudeCode => (
                "Claude Code",
                "claude_stream_json",
                vec![
                    "--print",
                    "--verbose",
                    "--output-format",
                    "stream-json",
                    "--include-partial-messages",
                ],
                Some("@anthropic-ai/claude-code"),
            ),
            Self::Cursor => (
                "Cursor",
                "cursor_stream_json",
                vec!["--print", "--output-format", "stream-json", "--force"],
                None,
            ),
            Self::Grok => (
                "Grok",
                "acp",
                vec!["agent", "stdio"],
                Some("@xai-official/grok"),
            ),
            Self::Opencode => ("OpenCode", "acp", vec!["acp"], Some("opencode-ai")),
            Self::Antigravity => ("Antigravity", "acp", vec![], None),
            Self::Pi => (
                "Pi",
                "pi_rpc",
                vec!["--mode", "rpc"],
                Some("@earendil-works/pi-coding-agent"),
            ),
            Self::Muse => (
                "Muse",
                "msp",
                vec!["serve", "--trust-workspace", "--disable-sandbox"],
                None,
            ),
            Self::Acp => ("ACP local command", "acp", vec![], None),
            Self::Omp => (
                "Oh My Pi",
                "omp_rpc",
                vec!["--mode", "rpc"],
                Some("@oh-my-pi/pi-coding-agent"),
            ),
        };
        let mut limitations=vec!["External runtime owns its tools; AiDEX does not intercept every tool. Full access runs as the current user with a terminable process tree, without filesystem or network confinement.".into(),"CLI auth readiness requires a supported account/status response; binary presence alone is not authentication.".into()];
        if self != Self::Omp {
            limitations.push("Only agent/full_access is currently selectable; vendor-specific confined modes require a verified enforcement probe.".into());
        }
        if self == Self::Antigravity {
            limitations.push("Configure the official ACP executable and literal launcher argv for this platform. No invented Windows launcher or host-keychain portability is claimed.".into());
        }
        if self == Self::Pi {
            limitations.push("RPC tool execution has no universal approval callback; supervised modes are unavailable.".into());
        }
        if self == Self::Omp {
            limitations.push("With full access, tools run without asking. In the other modes OMP asks before a tool that can change something, but not before it reads a file, and the agents it starts itself (subagents) run all their tools without asking.".into());
            limitations.push("A project's extensions, hooks, tools, commands, MCP servers and OMP settings, and OMP's subagents, stay off until you trust the workspace. The app has no way to do that yet, so for now they are off.".into());
            limitations.push("Project plugins, background commands and services, the language server, the debugger and the Cursor model provider are off for now.".into());
        }
        if matches!(self, Self::ClaudeCode | Self::Cursor) {
            limitations.push("Print protocol does not expose AiDEX approval mediation in this adapter; only explicit full access is supported.".into());
        }
        DriverInfo {
            driver: self,
            name: name.into(),
            protocol: protocol.into(),
            command: args.into_iter().map(str::to_owned).collect(),
            package: package.map(str::to_owned),
            modes: vec![Mode::Agent],
            permission_modes: if self == Self::Omp {
                vec![
                    PermissionMode::Supervised,
                    PermissionMode::AutoAcceptEdits,
                    PermissionMode::FullAccess,
                ]
            } else {
                vec![PermissionMode::FullAccess]
            },
            limitations,
            // `native_cli` and `profile_import` are the managed account
            // (`runtime.login.*`, `runtime.profile.import`); other drivers
            // refuse them with `auth_unsupported`.
            auth_methods: if self == Self::Codex {
                vec![
                    "native_cli".into(),
                    "profile_import".into(),
                    "codex_oauth".into(),
                    "vault".into(),
                ]
            } else {
                vec!["vault".into()]
            },
        }
    }
}
pub fn catalog() -> Vec<DriverInfo> {
    Driver::ALL.into_iter().map(Driver::info).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn a_listed_model_has_the_facts_the_runtime_states_and_no_others() {
        let read = |model: Value| {
            serde_json::to_value(RuntimeModel::listed("maker/m".into(), &model)).unwrap()
        };
        // As OMP 18.8.7 lists a model with everything, and a local one.
        assert_eq!(
            read(json!({
                "id": "m", "provider": "maker", "name": "Model M", "api": "x", "reasoning": true,
                "thinking": {"mode": "effort", "efforts": ["low", "high"]},
                "input": ["text", "image"], "contextWindow": 200000, "maxTokens": 32000,
                "cost": {"input": 3, "output": 15.5, "cacheRead": 0.3, "cacheWrite": 3.75},
            })),
            json!({
                "id": "maker/m", "name": "Model M", "reasoning": true, "images": true,
                "efforts": ["off", "low", "high"],
                "context_window": 200000, "max_output_tokens": 32000,
                "cost": {"input_per_million": 3.0, "output_per_million": 15.5},
            })
        );
        assert_eq!(
            read(json!({
                "id": "m", "provider": "maker", "name": "Local", "reasoning": false,
                "input": ["text"], "contextWindow": null, "maxTokens": 0,
                "cost": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0},
            })),
            json!({"id": "maker/m", "name": "Local", "reasoning": false, "images": false})
        );
        assert_eq!(
            read(json!({"id": "m", "provider": "maker"})),
            json!({"id": "maker/m", "name": "maker/m"})
        );
    }
}
