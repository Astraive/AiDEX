//! `aidex agent list` and `aidex agent test`: which OMP AiDEX uses on this
//! computer, and whether it starts.

use crate::{
    commands::omp::{find_omp, omp_error},
    exit::{CliError, Exit},
    output::Output,
};
use aidexd::bundled_omp::{
    ExecutableSource, OmpCompatibility, RuntimeError, TESTED_OMP, omp_version, test_omp,
};
use clap::Subcommand;
use serde::Serialize;
use std::{env, ffi::OsString, path::PathBuf, time::Duration};

/// How long OMP may take to start: all of it is read from the drive first.
const START_LIMIT: Duration = Duration::from_secs(45);

#[derive(Debug, Subcommand)]
pub enum AgentCommand {
    /// List supported agent runtimes and their availability.
    List,
    /// Start OMP and check that it answers. Needs no account and no network.
    Test,
}

#[derive(Debug, Serialize)]
pub struct AgentRuntime {
    pub id: &'static str,
    pub name: &'static str,
    /// An external agent AiDEX works without.
    pub optional: bool,
    pub available: bool,
    /// Where the program was found; missing when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<ExecutableSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Whether AiDEX is tested with that version. Any other one is used too.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compatibility: Option<OmpCompatibility>,
    pub tested_version: &'static str,
    /// The one that came with AiDEX was changed, and is not used.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub damaged: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl AgentRuntime {
    /// How it is said to a person.
    pub fn summary(&self) -> String {
        let source = match self.source {
            Some(ExecutableSource::Bundle) => "came with AiDEX",
            Some(ExecutableSource::Override) => "named by AIDEX_OMP",
            Some(ExecutableSource::Path | ExecutableSource::Configured) => {
                "installed on this computer"
            }
            None => "",
        };
        match (&self.version, &self.error) {
            (Some(version), _) if self.compatibility == Some(OmpCompatibility::Untested) => {
                format!("available ({version}, {source}; AiDEX is tested with {TESTED_OMP})")
            }
            (Some(version), _) => format!("available ({version}, {source})"),
            (None, Some(error)) => format!("unavailable ({error})"),
            (None, None) => "unavailable".into(),
        }
    }
}

#[derive(Debug, Serialize)]
struct AgentList {
    agents: Vec<AgentRuntime>,
}

/// The OMP that AiDEX uses, and its program if it says its version.
fn find() -> (AgentRuntime, Result<PathBuf, RuntimeError>) {
    let mut omp = AgentRuntime {
        id: "omp",
        name: "Oh My Pi",
        optional: true,
        available: false,
        source: None,
        version: None,
        compatibility: None,
        tested_version: TESTED_OMP,
        damaged: false,
        error: None,
    };
    let program = find_omp().and_then(|(program, source)| {
        omp.source = Some(source);
        let version = omp_version(&program, &host_path(), START_LIMIT)?;
        omp.available = true;
        omp.compatibility = Some(OmpCompatibility::of(&version));
        omp.version = Some(version);
        Ok(program)
    });
    if let Err(e) = &program {
        // Only the one that came with AiDEX is checked.
        omp.damaged = e.code == "integrity_failed";
        if omp.damaged {
            omp.source = Some(ExecutableSource::Bundle);
        }
        omp.error = Some(e.message.clone());
    }
    (omp, program)
}

/// The one a package manager installed needs Bun, which it looks for there.
fn host_path() -> OsString {
    env::var_os("PATH").unwrap_or_default()
}

pub fn oh_my_pi() -> AgentRuntime {
    find().0
}

/// Start the OMP that AiDEX uses and wait for its answer.
fn test() -> Result<AgentRuntime, CliError> {
    let (omp, program) = find();
    program
        .and_then(|program| test_omp(&program, &host_path(), START_LIMIT))
        .map_err(omp_error)?;
    Ok(omp)
}

pub fn run(command: AgentCommand, output: Output) -> Result<Exit, CliError> {
    match command {
        AgentCommand::List => {
            let list = AgentList {
                agents: vec![oh_my_pi()],
            };
            output.emit(&list, || {
                for agent in &list.agents {
                    println!("{} ({}): {}", agent.id, agent.name, agent.summary());
                }
            })?;
        }
        AgentCommand::Test => {
            let omp = test()?;
            output.emit(&omp, || {
                println!("{} starts and answers: {}", omp.name, omp.summary());
            })?;
        }
    }
    Ok(Exit::Success)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_reads_where_omp_is_from_and_whether_it_is_tested() {
        let omp = |source, version: &str| AgentRuntime {
            id: "omp",
            name: "Oh My Pi",
            optional: true,
            available: true,
            source: Some(source),
            compatibility: Some(OmpCompatibility::of(version)),
            version: Some(version.into()),
            tested_version: TESTED_OMP,
            damaged: false,
            error: None,
        };
        assert_eq!(
            omp(ExecutableSource::Bundle, "18.8.7").summary(),
            "available (18.8.7, came with AiDEX)"
        );
        assert_eq!(
            omp(ExecutableSource::Path, "19.0.0").summary(),
            "available (19.0.0, installed on this computer; AiDEX is tested with 18.8.7)"
        );
    }
}
