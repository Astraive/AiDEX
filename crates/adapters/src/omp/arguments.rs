//! The arguments a person gives OMP for every start. AiDEX decides itself which
//! conversation OMP opens, where it works and when it asks, so an argument about
//! one of these is refused by name. Without that it would be ignored, or take
//! the decision from AiDEX.
use crate::state::error;
use aidex_native_sessions::RuntimeError;

/// Arguments that choose a conversation, or keep it off the drive.
const CONVERSATION: [&str; 11] = [
    "--continue",
    "-c",
    "--resume",
    "-r",
    "--session",
    "--fork",
    "--from-claude",
    "--from-codex",
    "--no-session",
    "--session-dir",
    "--export",
];
/// Arguments that say when OMP asks before it runs a tool.
const PERMISSION: [&str; 3] = ["--approval-mode", "--auto-approve", "--yolo"];
/// Other arguments AiDEX sets.
const OWN: [&str; 2] = ["--mode", "--cwd"];
/// Arguments of OMP 18.8.7 whose value is the next one, even when that looks
/// like an argument itself.
const WITH_VALUE: [&str; 33] = [
    "--cwd",
    "--config",
    "--add-dir",
    "--mode",
    "--fork",
    "--provider",
    "--model",
    "--smol",
    "--slow",
    "--goal",
    "--prewalk-into",
    "--plan-yolo-into",
    "--max-time",
    "--service-tier",
    "--api-key",
    "--system-prompt",
    "--system-prompt-template",
    "--append-system-prompt",
    "--provider-session-id",
    "--prompt-cache-key",
    "--session-dir",
    "--models",
    "--tools",
    "--thinking",
    "--export",
    "--hook",
    "--extension",
    "-e",
    "--trusted-extension",
    "--plugin-dir",
    "--skills",
    "--approval-mode",
    "--profile",
];

/// Refuse the arguments that cannot work. `argv` can start with those of the
/// program that runs OMP's script, which are its own business.
pub(crate) fn check(argv: &[String]) -> Result<(), RuntimeError> {
    let mut refused = None;
    let mut arguments = argv.iter();
    while let Some(argument) = arguments.next() {
        let script = [".js", ".mjs", ".cjs", ".ts", ".py"];
        if !argument.starts_with('-') {
            if script.iter().any(|ending| argument.ends_with(ending)) {
                refused = None;
            }
            continue;
        }
        let name = match argument.split_once('=') {
            Some((name, _)) if name.starts_with("--") => name,
            _ => argument,
        };
        let problem = if CONVERSATION.contains(&name) {
            Some("AiDEX chooses which conversation OMP opens")
        } else if PERMISSION.contains(&name) {
            Some("The permission mode of a conversation says when OMP asks")
        } else if OWN.contains(&name) {
            Some("AiDEX sets it itself")
        } else if name == "--" {
            Some("OMP would not read the arguments AiDEX adds after it")
        } else {
            None
        };
        let missing = name == argument
            && WITH_VALUE.contains(&name)
            && arguments.next().is_none()
            && problem.is_none();
        let problem = problem.or(missing.then_some("It needs a value"));
        if let (None, Some(problem)) = (&refused, problem) {
            refused = Some(format!("Remove the argument {name}. {problem}."));
        }
    }
    match refused {
        Some(message) => Err(error("invalid_config", &message)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn checked(argv: &[&str]) -> Result<(), String> {
        let argv: Vec<_> = argv.iter().map(|&argument| argument.to_owned()).collect();
        check(&argv).map_err(|e| {
            assert_eq!(e.code, "invalid_config");
            e.message
        })
    }
    #[test]
    fn arguments_that_choose_a_conversation_or_a_permission_are_refused() {
        for name in CONVERSATION.iter().chain(&PERMISSION).chain(&OWN) {
            for argv in [
                vec![*name],
                vec!["--no-skills", name, "value"],
                vec!["--model", "local/one", name],
                vec!["dist/cli.js", name],
            ] {
                let message = checked(&argv).unwrap_err();
                assert!(message.contains(&format!("argument {name}.")), "{message}");
            }
            if name.starts_with("--") {
                let inline = format!("{name}=value");
                assert!(checked(&[&inline]).unwrap_err().contains(name));
            }
        }
        assert!(checked(&["--"]).is_err());
        assert!(checked(&["--no-skills", "--model"]).is_err());
    }
    #[test]
    fn other_arguments_and_their_values_are_kept() {
        for argv in [
            &[][..],
            &["--model", "local/one", "--no-skills"],
            &["--thinking=high", "--extension", "/drive/one.js"],
            // The text of a prompt, not an argument.
            &["--append-system-prompt", "--continue"],
            &["--system-prompt", "--yolo", "--no-rules"],
            // The program that runs OMP has arguments of its own.
            &["--cwd", "/drive", "dist/cli.js", "--model", "local/one"],
        ] {
            assert_eq!(checked(argv), Ok(()), "{argv:?}");
        }
    }
}
