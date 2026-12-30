//! OMP's slash commands: its own, and those of the project, the user and the
//! skills. OMP runs one when a prompt starts with it, so AiDEX sends such a
//! message as it is, without anything before it.
use aidex_events::redact::{redact_text, truncate_text};
use aidex_native_sessions::RuntimeCommand;
use serde_json::Value;
use std::collections::BTreeSet;

/// What AiDEX has controls of its own for (the model and the thinking level,
/// which it sets again for the next turn), and what would take the conversation
/// out of its workspace or delete it. They are not offered, and a message that
/// starts with one is a text for the agent.
const NOT_OFFERED: [&str; 7] = [
    "model",
    "switch",
    "modelpreset",
    "effort",
    "move",
    "wt",
    "session",
];
/// Most commands, and most bytes of a name, a description and a hint.
const MOST: usize = 512;
const NAME_BYTES: usize = 128;
const DESCRIPTION_BYTES: usize = 512;
const HINT_BYTES: usize = 256;

/// The commands in an `available_commands_update`; `None` when it has no list.
pub(super) fn read(frame: &Value) -> Option<Vec<RuntimeCommand>> {
    let mut names = BTreeSet::new();
    let commands = frame["commands"].as_array()?.iter().filter_map(|command| {
        let name = command["name"].as_str().filter(|name| offered(name))?;
        names.insert(name.to_owned()).then(|| RuntimeCommand {
            name: name.into(),
            aliases: texts(&command["aliases"])
                .filter(|alias| offered(alias))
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
fn offered(name: &str) -> bool {
    // OMP takes `model:mine` for the command `model`.
    let first = name.split(':').next().unwrap_or_default();
    !first.is_empty()
        && name.len() <= NAME_BYTES
        && !name.starts_with('/')
        && !name.contains(|c: char| c.is_whitespace() || c.is_control())
        && !NOT_OFFERED.contains(&first)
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

    fn listed() -> Vec<RuntimeCommand> {
        let commands = json!({"commands":[
            {"name":"compact","aliases":["shorten","model"],"description":"Compact","input":{"hint":"[focus]"}},
            {"name":"jobs","description":" ","subcommands":[{"name":"list"},{"name":"cancel"}]},
            {"name":"jobs","description":"Again"},
            {"name":"skill:review"},
            {"name":"model"}, {"name":"model:mine"}, {"name":"move"}, {"name":"session"},
            {"name":"two words"}, {"name":"/slash"}, {"name":""}, {"name":7}, {}, "odd",
        ]});
        read(&commands).unwrap()
    }
    #[test]
    fn only_what_can_be_run_here_is_listed() {
        let commands = listed();
        let names: Vec<_> = commands.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["compact", "jobs", "skill:review"]);
        assert_eq!(commands[0].aliases, ["shorten"]);
        assert_eq!(commands[0].input_hint.as_deref(), Some("[focus]"));
        assert_eq!(commands[1].description, None);
        assert_eq!(commands[1].input_hint.as_deref(), Some("[list|cancel]"));
        for odd in [json!({}), json!({"commands":{}}), json!(null)] {
            assert_eq!(read(&odd), None);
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
        let commands = listed();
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
            "/skill",
            "/",
            "",
        ] {
            assert!(!runs(&commands, message), "{message}");
        }
    }
}
