//! Shell control flow in front of a command. The lexer splits `if a; then b; fi` into
//! `if a`, `then b`, and `fi`; this module drops the keywords so that the commands
//! they introduce are classified exactly like bare ones.

use super::{
    lexer::Dialect,
    programs::{Ctx, classify_words},
    shell::ShellRisk,
};

/// POSIX reserved words that open a compound command.
const OPENERS: [&str; 6] = ["if", "while", "until", "for", "select", "case"];
/// POSIX reserved words that close one.
const CLOSERS: [&str; 3] = ["fi", "done", "esac"];
/// POSIX reserved words directly followed by a command.
const INTRODUCERS: [&str; 5] = ["then", "elif", "else", "do", "!"];

/// A definition can replace any later program name, so program names stop describing
/// what the line runs.
pub(super) const FUNCTION_REASON: &str = "defines a shell function";

/// The words of `words` that form a command, without leading control-flow syntax.
/// Empty for pure headers such as `for name in ...`.
pub(super) fn command<'a>(words: &'a [String], ctx: &mut Ctx<'_>) -> &'a [String] {
    match ctx.dialect {
        Dialect::Posix => posix(words, ctx),
        Dialect::Cmd => cmd(words, ctx),
        Dialect::PowerShell => match words.split_first() {
            Some((first, rest)) if first.eq_ignore_ascii_case("return") => rest,
            _ => words,
        },
    }
}

/// How many POSIX compound commands the keywords leading `words` open, minus the
/// number they close.
pub(super) fn nesting(words: &[String]) -> isize {
    let mut depth = 0;
    for word in words {
        let word = word.as_str();
        if is_opener(word) {
            depth += 1;
            if matches!(word, "for" | "select" | "case") {
                break;
            }
        } else if CLOSERS.contains(&word) {
            depth -= 1;
        } else if !(INTRODUCERS.contains(&word) || word == "time") {
            break;
        }
    }
    depth
}

pub(super) fn is_opener(word: &str) -> bool {
    OPENERS.contains(&word)
}

/// Reserved words that can stand in front of a command.
pub(super) fn is_reserved(word: &str) -> bool {
    is_opener(word) || INTRODUCERS.contains(&word) || matches!(word, "coproc" | "time")
}

fn posix<'a>(mut words: &'a [String], ctx: &mut Ctx<'_>) -> &'a [String] {
    while let Some((first, rest)) = words.split_first() {
        words = match first.as_str() {
            // `for name do ...` runs the body directly; otherwise `do` starts a new segment.
            "for" | "select" => match rest.get(1) {
                Some(word) if word == "do" => &rest[2..],
                _ => return &[],
            },
            // The pattern's `)` ends the segment, so the branch is a segment of its own.
            "case" => return &[],
            "coproc" => match rest.get(1) {
                Some(next) if is_reserved(next) => &rest[1..],
                _ => rest,
            },
            "function" => {
                ctx.raise(ShellRisk::High, FUNCTION_REASON);
                rest.get(1..).unwrap_or_default()
            }
            // As a plain prefix `time` is a wrapper program; here it precedes a keyword.
            "time" => {
                let skip = rest.iter().take_while(|word| *word == "-p").count();
                if !rest.get(skip).is_some_and(|next| is_reserved(next)) {
                    return words;
                }
                ctx.acc.program("time");
                &rest[skip..]
            }
            word if is_opener(word) || CLOSERS.contains(&word) || INTRODUCERS.contains(&word) => {
                rest
            }
            _ => return words,
        };
    }
    words
}

fn cmd<'a>(mut words: &'a [String], ctx: &mut Ctx<'_>) -> &'a [String] {
    while let Some((first, rest)) = words.split_first() {
        words = match undecorated(first).to_ascii_lowercase().as_str() {
            "" | "do" | "else" | "call" => rest,
            // The parenthesised set and the `do` clause are segments of their own.
            "for" => return &[],
            "if" => condition(rest, ctx),
            _ => return words,
        };
    }
    words
}

/// A cmd.exe program word without the echo-suppressing `@` or the quote that opens a
/// `for /f ... in ('command')` set.
pub(super) fn undecorated(word: &str) -> &str {
    word.trim_start_matches(['@', '\''])
}

/// The command after a cmd.exe `if` condition.
fn condition<'a>(rest: &'a [String], ctx: &mut Ctx<'_>) -> &'a [String] {
    let skip = rest
        .iter()
        .take_while(|word| word.eq_ignore_ascii_case("/i") || word.eq_ignore_ascii_case("not"))
        .count();
    let rest = &rest[skip..];
    let after = |count: usize| rest.get(count..).unwrap_or_default();
    let Some(first) = rest.first() else {
        return &[];
    };
    if ["exist", "defined", "errorlevel", "cmdextversion"]
        .iter()
        .any(|test| first.eq_ignore_ascii_case(test))
    {
        return after(2);
    }
    // The lexer drops quotes, so `a==""` and `a== b` look alike: check both readings.
    if first.ends_with("==") {
        classify_words(after(2), ctx);
        return after(1);
    }
    if first.contains("==") {
        return after(1);
    }
    match rest.get(1).map(String::as_str) {
        Some("==") => {
            classify_words(after(3), ctx);
            after(2)
        }
        Some(operator) if operator.starts_with("==") => after(2),
        _ => after(3),
    }
}
