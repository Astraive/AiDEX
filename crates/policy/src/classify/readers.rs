//! Options and scripts that make an otherwise read-only program run commands or write
//! files (`sort --compress-program`, `sed '1e cmd'`, `rg --pre`).

use super::{
    lexer::Dialect,
    options::{self, Options, Spec},
};

/// What an invocation of a read-only program does beyond reading.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Effect {
    Runs(&'static str),
    Writes(&'static str),
}

use Effect::{Runs, Writes};

const RUNS: Effect = Runs("an option makes a read-only program run a command");
const WRITES: Effect = Writes("an option makes a read-only program write a file");

/// The strongest effect of `program args`, or `None` when it only reads.
pub(super) fn effect(program: &str, args: &[String], dialect: Dialect) -> Option<Effect> {
    let given = |short: &'static str, long: &'static [&'static str]| {
        options::permuted(args, Spec::new(short, long))
    };
    let when = |condition: bool, effect: Effect| condition.then_some(effect);
    match program {
        "sed" => sed(args),
        "awk" | "gawk" | "nawk" => awk(args),
        "sort" => {
            const LONG: [&str; 9] = [
                "batch-size",
                "buffer-size",
                "compress-program",
                "field-separator",
                "files0-from",
                "key",
                "output",
                "parallel",
                "temporary-directory",
            ];
            let (options, _) = given("k:o:S:T:t:", &LONG);
            let windows = dialect != Dialect::Posix
                && args.iter().any(|arg| {
                    ["/o", "/output"]
                        .iter()
                        .any(|name| arg.eq_ignore_ascii_case(name))
                });
            when(options.has(&["compress-program"]), RUNS)
                .or(when(windows || options.has(&["o", "output"]), WRITES))
        }
        "uniq" => {
            let (_, operands) = given("f:s:w:", &["check-chars", "skip-chars", "skip-fields"]);
            when(operands.len() > 1, WRITES)
        }
        "xxd" => {
            let (_, operands) = given("c:g:l:n:o:R:s:", &[]);
            when(operands.len() > 1, WRITES)
        }
        "base64" => {
            let (options, _) = given("b:o:w:", &["output", "wrap"]);
            when(options.has(&["o", "output"]), WRITES)
        }
        "openssl" => {
            let has = |names: &[&str]| args.iter().any(|arg| names.contains(&arg.as_str()));
            when(
                has(&["-engine", "-provider", "-provider-path", "-config"]),
                RUNS,
            )
            .or(when(has(&["-out"]), WRITES))
        }
        // `certutil -decode IN OUT`.
        "certutil" => Some(WRITES),
        "tree" => {
            let (options, _) = given("H:I:L:o:P:T:", &[]);
            when(options.has(&["o"]), WRITES)
        }
        "yq" => {
            let (options, _) = given("I:o:p:", &[]);
            when(
                options.has(&["i", "inplace", "in-place", "s", "split-exp"]),
                WRITES,
            )
        }
        "man" => {
            let (options, _) = given(
                "C:E:e:H::L:M:m:P:p:R:r:S:s:T::X::",
                &["config-file", "pager"],
            );
            let html = |name: &str| name.len() > 1 && "html".starts_with(name);
            when(
                options.has(&["C", "config-file", "H", "P", "pager"])
                    || options.given.iter().any(|(name, _)| html(name)),
                RUNS,
            )
        }
        "rg" => {
            let (options, _) = given(
                "A:B:C:E:e:f:g:j:M:m:r:T:t:",
                &["pre", "pre-glob", "hostname-bin", "regexp"],
            );
            when(options.has(&["pre", "hostname-bin"]), RUNS)
        }
        "ag" | "ack" => {
            let (options, _) = given("A:B:C:m:", &["pager", "ackrc"]);
            when(options.has(&["pager", "ackrc"]), RUNS)
        }
        "less" | "more" => {
            const LONG: [&str; 6] = [
                "LOG-FILE",
                "log-file",
                "lesskey-content",
                "lesskey-file",
                "lesskey-src",
                "tag-file",
            ];
            let (options, operands) = given("b:h:j:k:O:o:P:p:T:t:x:y:z:", &LONG);
            let command = |operand: &&str| {
                operand.strip_prefix('+').is_some_and(|start| {
                    !(matches!(start, "F" | "G") || start.chars().all(|ch| ch.is_ascii_digit()))
                })
            };
            when(
                options.has(&["k", "lesskey-content", "lesskey-file", "lesskey-src"])
                    || operands.iter().any(command),
                RUNS,
            )
            .or(when(
                options.has(&["O", "o", "LOG-FILE", "log-file"]),
                WRITES,
            ))
        }
        _ => None,
    }
}

/// awk programs run commands through `system`, pipes, and extensions, and write files
/// through redirections. Only `-F` and `-v` are options without such effects.
fn awk(args: &[String]) -> Option<Effect> {
    const EFFECT: Effect = Runs("awk program runs commands or writes files");
    let parsed = options::leading(args, Spec::new("F:v:", &[]));
    if parsed
        .given
        .iter()
        .any(|(name, _)| !matches!(*name, "F" | "v" | "version"))
    {
        return Some(EFFECT);
    }
    let program = parsed.operands.first()?;
    let plain = program.replace("||", "").replace(">=", "");
    (plain.contains(['|', '>', '@']) || plain.contains("system") || plain.contains("getline"))
        .then_some(EFFECT)
}

/// sed scripts run commands (`e`, `s///e`) and write files (`w`, `W`, `s///w`). Scripts
/// other than plain printing, deletion, and substitution are not assumed to be harmless.
fn sed(args: &[String]) -> Option<Effect> {
    const LONG: [&str; 3] = ["expression", "file", "line-length"];
    const PLAIN: [&str; 24] = [
        "E",
        "n",
        "r",
        "s",
        "u",
        "z",
        "e",
        "l",
        "expression",
        "line-length",
        "quiet",
        "silent",
        "regexp-extended",
        "separate",
        "unbuffered",
        "null-data",
        "zero-terminated",
        "posix",
        "debug",
        "sandbox",
        "follow-symlinks",
        "help",
        "version",
        "",
    ];
    const SCRIPT: Effect = Runs("sed script may run commands or write files");
    let (options, operands): (Options<'_>, Vec<&str>) =
        options::permuted(args, Spec::new("e:f:I::i::l:", &LONG));
    let in_place =
        |name: &str| matches!(name, "i" | "I") || (name.len() > 1 && "in-place".starts_with(name));
    if options.given.iter().any(|(name, _)| in_place(name)) {
        return Some(Writes("edits files in place"));
    }
    if options.given.iter().any(|(name, _)| !PLAIN.contains(name)) {
        return Some(SCRIPT);
    }
    let mut scripts: Vec<&str> = options.values(&["e", "expression"]).collect();
    if scripts.is_empty() {
        scripts.extend(operands.first());
    }
    // sed joins several `-e` scripts with newlines.
    let script: Vec<char> = scripts.join("\n").chars().collect();
    (!SedScript { script, pos: 0 }.is_plain()).then_some(SCRIPT)
}

/// Recognises scripts made only of sed commands that print, delete, or rewrite lines.
struct SedScript {
    script: Vec<char>,
    pos: usize,
}

impl SedScript {
    fn peek(&self) -> Option<char> {
        self.script.get(self.pos).copied()
    }

    fn skip_while(&mut self, matches: impl Fn(char) -> bool) {
        while self.peek().is_some_and(&matches) {
            self.pos += 1;
        }
    }

    fn is_plain(&mut self) -> bool {
        loop {
            self.skip_while(|ch| ch.is_whitespace() || matches!(ch, ';' | '{' | '}'));
            if self.peek().is_none() {
                return true;
            }
            if !self.plain_command() {
                return false;
            }
        }
    }

    /// One command with its addresses; `false` when it is not known to be harmless.
    fn plain_command(&mut self) -> bool {
        if !self.address() {
            return false;
        }
        self.skip_while(char::is_whitespace);
        if self.peek() == Some(',') {
            self.pos += 1;
            self.skip_while(|ch| ch.is_whitespace() || matches!(ch, '+' | '~'));
            if !self.address() {
                return false;
            }
        }
        self.skip_while(|ch| ch.is_whitespace() || ch == '!');
        let Some(command) = self.peek() else {
            return false;
        };
        self.pos += 1;
        match command {
            '{' | 'p' | 'P' | 'd' | 'D' | 'g' | 'G' | 'h' | 'H' | 'n' | 'N' | 'x' | 'z' | 'F'
            | '=' => true,
            'l' | 'q' | 'Q' => {
                self.skip_while(|ch| ch == ' ' || ch.is_ascii_digit());
                true
            }
            '#' => {
                self.skip_while(|ch| ch != '\n');
                true
            }
            's' | 'y' => {
                let Some(delimiter) = self.peek().filter(|ch| !matches!(ch, '\n' | '\\')) else {
                    return false;
                };
                self.pos += 1;
                if !(self.text(delimiter) && self.text(delimiter)) {
                    return false;
                }
                // `e` and `w` are left for the next command, which refuses them.
                self.skip_while(|ch| {
                    ch.is_ascii_digit() || matches!(ch, 'g' | 'p' | 'i' | 'I' | 'm' | 'M')
                });
                true
            }
            _ => false,
        }
    }

    /// Skip an address, if there is one.
    fn address(&mut self) -> bool {
        match self.peek() {
            // The last line, unless what follows reads like `$name` or `${name}`.
            Some('$') => {
                self.pos += 1;
                let next = |offset: usize| self.script.get(self.pos + offset);
                let word =
                    |ch: Option<&char>| ch.is_some_and(|ch| ch.is_alphanumeric() || *ch == '_');
                return !(next(0) == Some(&'{') || (word(next(0)) && word(next(1))));
            }
            Some(ch) if ch.is_ascii_digit() => {
                self.skip_while(|ch| ch.is_ascii_digit() || ch == '~');
            }
            Some(open @ ('/' | '\\')) => {
                self.pos += 1;
                let mut delimiter = open;
                if open == '\\' {
                    let Some(custom) = self.peek() else {
                        return false;
                    };
                    self.pos += 1;
                    delimiter = custom;
                }
                if !self.text(delimiter) {
                    return false;
                }
                self.skip_while(|ch| matches!(ch, 'I' | 'M'));
            }
            _ => {}
        }
        true
    }

    /// Skip text up to an unescaped `delimiter`. A shell variable in it could hold
    /// anything, so it does not count as plain text.
    fn text(&mut self, delimiter: char) -> bool {
        while let Some(ch) = self.peek() {
            self.pos += 1;
            if ch == delimiter {
                return true;
            }
            match ch {
                '\\' => self.pos += 1,
                '$' if self
                    .peek()
                    .is_some_and(|next| next.is_alphanumeric() || "_{(".contains(next)) =>
                {
                    return false;
                }
                _ => {}
            }
        }
        false
    }
}
