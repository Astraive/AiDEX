//! OMP's slash commands: its own, and those of the project, the user and the
//! skills. OMP runs one when a prompt starts with it, so AiDEX sends such a
//! message as it is, without anything before it.
use aidex_events::redact::{redact_text, truncate_text};
use aidex_native_sessions::{COMPACT_COMMAND, RuntimeCommand};
use serde_json::Value;
use std::collections::BTreeSet;

/// OMP's own commands a person can run here. Each was read in OMP 18.8.7: it
/// shows something, or it changes the conversation or how the model works on
/// it. A command that is not on the list is not offered, and a message that
/// starts with it is a text for the agent. So are those AiDEX has controls of
/// its own for, such as the model, and any a later OMP adds.
const OWN: [&str; 13] = [
    COMPACT_COMMAND,
    "context",
    "extended-context",
    "fast",
    "force",
    "handoff",
    "jobs",
    "retry",
    "shake",
    "skillful",
    "slow",
    "tools",
    "usage",
];
/// Most commands, and most bytes of a name, a description and a hint.
const MOST: usize = 512;
const NAME_BYTES: usize = 128;
const DESCRIPTION_BYTES: usize = 512;
const HINT_BYTES: usize = 256;

/// The commands in an `available_commands_update` a person can run; `None`
/// when it has no list. Those that are programs count only in a `trusted`
/// workspace.
pub(super) fn read(frame: &Value, trusted: bool) -> Option<Vec<RuntimeCommand>> {
    let listed = frame["commands"].as_array()?;
    let own: BTreeSet<_> = listed
        .iter()
        .filter(|command| is_own(command))
        .flat_map(|command| {
            command["name"]
                .as_str()
                .into_iter()
                .chain(texts(&command["aliases"]))
        })
        .collect();
    let mut names = BTreeSet::new();
    let commands = listed.iter().filter_map(|command| {
        let name = command["name"].as_str().filter(|name| well_formed(name))?;
        let offered = match command["source"].as_str() {
            _ if is_own(command) => OWN.contains(&name),
            // OMP takes `model:mine` for its own command `model`.
            _ if own.contains(name.split(':').next().unwrap_or_default()) => false,
            // A text for the agent.
            Some("skill" | "file") => true,
            _ => trusted,
        };
        if !offered || !names.insert(name.to_owned()) {
            return None;
        }
        Some(RuntimeCommand {
            name: name.into(),
            aliases: texts(&command["aliases"])
                .filter(|alias| well_formed(alias) && !alias.contains(':'))
                .map(str::to_owned)
                .collect(),
            description: command["description"]
                .as_str()
                .filter(|text| !text.trim().is_empty())
                .map(|text| bounded(text, DESCRIPTION_BYTES)),
            input_hint: hint(command),
        })
    });
    Some(commands.take(MOST).collect())
}
/// Those of `commands` that every conversation has.
pub(super) fn everywhere(commands: Vec<RuntimeCommand>) -> Vec<RuntimeCommand> {
    let own = |command: &RuntimeCommand| OWN.contains(&command.name.as_str());
    commands.into_iter().filter(own).collect()
}
/// Whether a listed command is OMP's own. One that does not say where it comes
/// from is treated as one.
fn is_own(command: &Value) -> bool {
    command["source"]
        .as_str()
        .is_none_or(|source| source == "builtin")
}
/// Whether OMP can shorten the conversation.
pub(crate) fn compact(commands: &[RuntimeCommand]) -> bool {
    commands.iter().any(|c| c.name == COMPACT_COMMAND)
}
/// Whether `message` starts with one of `commands`. OMP also takes what follows
/// a name after a colon.
pub(super) fn runs(commands: &[RuntimeCommand], message: &str) -> bool {
    let Some(typed) = message.strip_prefix('/') else {
        return false;
    };
    let word = typed.split(char::is_whitespace).next().unwrap_or_default();
    let known = |name: &str| {
        let is = |command: &RuntimeCommand| {
            command.name == name || command.aliases.iter().any(|alias| alias == name)
        };
        commands.iter().any(is)
    };
    known(word) || word.split_once(':').is_some_and(|(name, _)| known(name))
}
/// What a command prints without the codes that color it in a terminal.
pub(super) fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut left = text.chars();
    while let Some(c) = left.next() {
        if c != '\u{1b}' {
            plain.push(c);
            continue;
        }
        match left.next() {
            // Until the letter that names the code.
            Some('[') => drop(left.find(|c| ('@'..='~').contains(c))),
            // A link or a title, until the bell or `ESC \`.
            Some(']') => {
                let end = left.find(|c| matches!(c, '\u{7}' | '\u{1b}'));
                if end == Some('\u{1b}') {
                    left.next();
                }
            }
            _ => {}
        }
    }
    plain
}
fn well_formed(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with([':', '/'])
        && name.len() <= NAME_BYTES
        && !name.contains(|c: char| c.is_whitespace() || c.is_control())
        && redact_text(name) == name
}
/// What to type after the name: OMP's own words, or the names of its parts.
fn hint(command: &Value) -> Option<String> {
    if let Some(hint) = command["input"]["hint"].as_str() {
        return (!hint.trim().is_empty()).then(|| bounded(hint, HINT_BYTES));
    }
    let parts = command["subcommands"].as_array()?;
    let parts: Vec<_> = parts.iter().filter_map(|p| p["name"].as_str()).collect();
    (!parts.is_empty()).then(|| bounded(&format!("[{}]", parts.join("|")), HINT_BYTES))
}
fn texts(list: &Value) -> impl Iterator<Item = &str> {
    let list = list.as_array().into_iter().flatten();
    list.filter_map(Value::as_str)
}
fn bounded(text: &str, bytes: usize) -> String {
    truncate_text(&redact_text(text), bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn listed(trusted: bool) -> Vec<RuntimeCommand> {
        let commands = json!({"commands":[
            {"name":"compact","aliases":["shorten","short:"],"description":"Compact","input":{"hint":"[focus]"},"source":"builtin"},
            {"name":"jobs","description":" ","subcommands":[{"name":"list"},{"name":"cancel"}],"source":"builtin"},
            {"name":"jobs","description":"Again","source":"file"},
            {"name":"model","aliases":["models"],"source":"builtin"},
            {"name":"move","source":"builtin"}, {"name":"new-in-omp","source":"builtin"}, {"name":"unsaid"},
            {"name":"skill:review","source":"skill"}, {"name":"ui:page","source":"file"},
            {"name":"model:mine","source":"file"}, {"name":"models:mine","source":"skill"}, {"name":"unsaid:mine","source":"file"},
            {"name":"check","source":"custom"}, {"name":"deploy","source":"extension"}, {"name":"server:ask","source":"mcp_prompt"}, {"name":"odd","source":"later"},
            {"name":"two words","source":"file"}, {"name":"/slash","source":"file"}, {"name":":colon","source":"file"}, {"name":"","source":"file"}, {"name":7}, {}, "odd",
        ]});
        read(&commands, trusted).unwrap()
    }
    fn names(commands: &[RuntimeCommand]) -> Vec<&str> {
        commands.iter().map(|c| c.name.as_str()).collect()
    }
    #[test]
    fn only_what_can_be_run_here_is_listed() {
        let commands = listed(false);
        assert_eq!(
            names(&commands),
            ["compact", "jobs", "skill:review", "ui:page"]
        );
        assert_eq!(commands[0].aliases, ["shorten"]);
        assert_eq!(commands[0].input_hint.as_deref(), Some("[focus]"));
        assert_eq!(commands[1].description, None);
        assert_eq!(commands[1].input_hint.as_deref(), Some("[list|cancel]"));
        // Programs too, once a person trusted them.
        let trusted = listed(true);
        assert_eq!(
            names(&trusted)[4..],
            ["check", "deploy", "server:ask", "odd"]
        );
        assert_eq!(names(&everywhere(trusted)), ["compact", "jobs"]);
        for odd in [json!({}), json!({"commands":{}}), json!(null)] {
            assert_eq!(read(&odd, true), None);
        }
    }
    #[test]
    fn what_a_command_prints_has_no_terminal_codes() {
        for (printed, expected) in [
            ("a \u{1b}[38;5;243m█░\u{1b}[39m b\nc", "a █░ b\nc"),
            (
                "\u{1b}]8;;https://a.b\u{7}link\u{1b}]8;;\u{1b}\\ end",
                "link end",
            ),
            ("[1] ok \u{1b}", "[1] ok "),
            ("cut \u{1b}[38", "cut "),
        ] {
            assert_eq!(plain(printed), expected);
        }
    }
    #[test]
    fn a_message_runs_a_command_only_when_it_starts_with_one() {
        let commands = listed(true);
        for message in [
            "/compact",
            "/compact the start",
            "/shorten",
            "/compact:the start",
            "/jobs\nlist",
            "/skill:review now",
        ] {
            assert!(runs(&commands, message), "{message}");
        }
        for message in [
            "compact",
            " /compact",
            "/compacted",
            "/usr/bin/env",
            "/model small",
            "/model:mine",
            "/models:mine",
            "/new-in-omp",
            "/skill",
            "/",
            "",
        ] {
            assert!(!runs(&commands, message), "{message}");
        }
    }
}
