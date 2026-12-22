//! Programs that run other code: privilege wrappers, nested shells, `eval`-style
//! evaluators, and script interpreters.

use super::{
    lexer::Dialect,
    loading,
    options::{self, Spec},
    packages,
    programs::{Ctx, classify_words, has_flag, is_assignment, operands},
    shell::ShellRisk,
};

/// Programs that run another command line.
pub(super) fn wrappers(program: &str, args: &[String], ctx: &mut Ctx<'_>) -> bool {
    match program {
        "sudo" | "doas" | "gsudo" | "pkexec" | "runas" | "su" => elevated(program, args, ctx),
        "env" => environment(args, ctx),
        "export" | "declare" | "typeset" | "readonly" => {
            ctx.raise(ShellRisk::Medium, "sets shell variables");
            loading::assignments(args, ctx);
        }
        "set" if ctx.dialect == Dialect::Cmd && !args.is_empty() => {
            ctx.raise(ShellRisk::Medium, "sets shell variables");
            loading::assignments(args, ctx);
        }
        "nohup" | "time" | "nice" | "ionice" | "stdbuf" | "exec" | "builtin" | "caffeinate"
        | "chrt" | "taskset" | "unbuffer" | "watch" | "strace" | "ltrace" | "command" => {
            launcher(program, args, ctx);
        }
        "timeout" => {
            if args.first().is_some_and(|arg| arg.starts_with('/')) {
                ctx.raise(ShellRisk::Low, "waits for a timeout");
            } else {
                let rest = options::leading(args, TIMEOUT).operands;
                classify_words(rest.get(1..).unwrap_or_default(), ctx);
            }
        }
        "xargs" => {
            ctx.raise(ShellRisk::Medium, "runs a command for each input item");
            classify_words(options::leading(args, XARGS).operands, ctx);
        }
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" | "ash" | "csh" | "tcsh" => {
            posix_shell(args, ctx);
        }
        "cmd" => {
            match args
                .iter()
                .position(|arg| arg.eq_ignore_ascii_case("/c") || arg.eq_ignore_ascii_case("/k"))
            {
                Some(index) => ctx.nested(&args[index + 1..].join(" "), Dialect::Cmd),
                None => {
                    ctx.facts.stdin_executor = true;
                    ctx.raise(ShellRisk::Medium, "starts a command interpreter");
                }
            }
        }
        "powershell" | "pwsh" | "powershell_ise" => powershell(args, ctx),
        "eval" => ctx.evaluated(
            &args.join(" "),
            ctx.dialect,
            "evaluates dynamically constructed code",
        ),
        "iex" | "invoke-expression" => {
            if args.is_empty() {
                ctx.facts.stdin_executor = true;
                ctx.acc.evaluator = true;
                ctx.raise(ShellRisk::Medium, "evaluates piped input as code");
            } else {
                ctx.evaluated(
                    &args.join(" "),
                    Dialect::PowerShell,
                    "evaluates dynamically constructed code",
                );
            }
        }
        "source" | "." => ctx.raise(ShellRisk::Medium, "runs a script in the current shell"),
        "start-process" | "saps" | "start" => {
            ctx.raise(ShellRisk::Medium, "starts a separate process");
            if has_flag(args, &["runas"]) {
                ctx.raise(ShellRisk::High, "runs with elevated privileges");
            }
            let program: Vec<String> = args
                .iter()
                .filter(|arg| !arg.starts_with(['-', '/']))
                .cloned()
                .collect();
            classify_words(&program, ctx);
        }
        "invoke-command" | "icm" => {
            if args
                .iter()
                .any(|arg| arg.to_ascii_lowercase().starts_with("-computer"))
            {
                ctx.acc.network();
                ctx.raise(ShellRisk::High, "runs commands on another computer");
            } else {
                ctx.raise(ShellRisk::Medium, "runs a script block");
            }
        }
        _ => return false,
    }
    true
}

const TIMEOUT: Spec = Spec::new("k:s:", &["kill-after", "signal"]);
const XARGS: Spec = Spec::new(
    "a:d:E:e::I:i::J:L:l::n:P:R:S:s:",
    &[
        "arg-file",
        "delimiter",
        "max-args",
        "max-procs",
        "max-chars",
        "process-slot-var",
    ],
);

/// Programs that run the rest of their line as another user.
fn elevated(program: &str, args: &[String], ctx: &mut Ctx<'_>) {
    const SUDO: Spec = Spec::new(
        "C:D:g:h:p:R:r:T:t:U:u:",
        &[
            "chdir",
            "chroot",
            "close-from",
            "command-timeout",
            "group",
            "host",
            "other-user",
            "prompt",
            "role",
            "type",
            "user",
        ],
    );
    const SU: Spec = Spec::new(
        "c:G:g:s:w:",
        &[
            "command",
            "group",
            "session-command",
            "shell",
            "supp-group",
            "whitelist-environment",
        ],
    );
    ctx.raise(ShellRisk::High, "runs with elevated privileges");
    match program {
        "su" => {
            // `su [options] [-] [user] [options]`: everything else goes to the shell.
            let mut rest = args;
            loop {
                let parsed = options::leading(rest, SU);
                for command in parsed.values(&["c", "command", "session-command"]) {
                    ctx.nested(command, Dialect::Posix);
                }
                match parsed.operands.split_first() {
                    Some((_, after)) => rest = after,
                    None => break,
                }
            }
            ctx.facts.stdin_executor = true;
        }
        "runas" => {
            let skip = args.iter().take_while(|arg| arg.starts_with('/')).count();
            classify_words(&args[skip..], ctx);
        }
        _ => classify_words(options::leading(args, SUDO).operands, ctx),
    }
}

fn environment(args: &[String], ctx: &mut Ctx<'_>) {
    const ENV: Spec = Spec::new("a:C:P:S:u:", &["argv0", "chdir", "split-string", "unset"]);
    let parsed = options::leading(args, ENV);
    if parsed.has(&["P"]) {
        loading::variable("PATH", ctx);
    }
    let rest = match parsed.operands.split_first() {
        Some((first, rest)) if first == "-" => rest,
        _ => parsed.operands,
    };
    // `-S 'NAME=value command'` splits its value into more words of the command line.
    let split: Vec<&str> = parsed.values(&["S", "split-string"]).collect();
    if !split.is_empty() {
        ctx.nested(
            &format!("env {} {}", split.join(" "), rest.join(" ")),
            Dialect::Posix,
        );
        return;
    }
    let skip = rest.iter().take_while(|arg| is_assignment(arg)).count();
    loading::assignments(&rest[..skip], ctx);
    if rest.len() == skip {
        ctx.raise(
            ShellRisk::Medium,
            "prints environment variables, which may contain secrets",
        );
    } else {
        classify_words(&rest[skip..], ctx);
    }
}

/// Programs that run the rest of their line with other scheduling, buffering, or
/// tracing. Only the options listed here take a value: the word after any other one
/// is the command.
fn launcher(program: &str, args: &[String], ctx: &mut Ctx<'_>) {
    let spec = match program {
        "time" => Spec::new("f:o:", &["format", "output"]),
        "nice" => Spec::new("n:", &["adjustment"]),
        "ionice" => Spec::new("c:n:P:p:u:", &["class", "classdata", "pgid", "pid", "uid"]),
        "stdbuf" => Spec::new("e:i:o:", &["error", "input", "output"]),
        "exec" => Spec::new("a:", &[]),
        "caffeinate" => Spec::new("t:w:", &[]),
        "chrt" => Spec::new(
            "D:P:T:",
            &["sched-deadline", "sched-period", "sched-runtime"],
        ),
        "watch" => Spec::new("d::n:q:s:", &["equexit", "interval", "shotsdir"]),
        "strace" => Spec::new(
            "a:b:E:e:I:O:o:P:p:S:s:U:u:X:",
            &[
                "abbrev",
                "argv0",
                "attach",
                "columns",
                "const-print-style",
                "detach-on",
                "env",
                "fault",
                "inject",
                "interruptible",
                "output",
                "raw",
                "read",
                "signal",
                "stack-trace-frame-limit",
                "status",
                "string-limit",
                "summary-columns",
                "summary-sort-by",
                "summary-syscall-overhead",
                "syscall-limit",
                "trace",
                "trace-fds",
                "trace-path",
                "user",
                "verbose",
                "write",
                "!stack-trace",
                "!summary",
            ],
        ),
        "ltrace" => Spec::new(
            "A:a:D:e:F:l:n:o:p:s:u:w:x:",
            &[
                "align", "config", "debug", "indent", "library", "output", "where",
            ],
        ),
        // `nohup`, `builtin`, `command`, `unbuffer`, and `taskset`.
        _ => Spec::new("", &[]),
    };
    let parsed = options::leading(args, spec);
    let rest = parsed.operands;
    match program {
        "strace" | "ltrace" => {
            ctx.raise(ShellRisk::Medium, "traces a program");
            for variable in parsed.values(&["E", "env"]) {
                loading::assignments([&variable.to_owned()], ctx);
            }
            for target in parsed.values(&["o", "output"]) {
                if let Some(command) = target.strip_prefix(['|', '!']) {
                    ctx.nested(command, Dialect::Posix);
                }
            }
        }
        "time" if parsed.has(&["o", "output"]) => {
            ctx.acc.writes();
            ctx.raise(ShellRisk::Medium, "writes timings to a file");
        }
        _ => {}
    }
    match program {
        // `watch` hands its joined arguments to a shell.
        "watch" => ctx.nested(&rest.join(" "), Dialect::Posix),
        // The CPU mask or list, and the priority, come before the command.
        "taskset" => classify_words(rest.get(1..).unwrap_or_default(), ctx),
        "chrt" => {
            let priority = rest.first().is_some_and(|word| word.parse::<i64>().is_ok());
            classify_words(&rest[usize::from(priority)..], ctx);
        }
        _ => classify_words(rest, ctx),
    }
}

const SHELL: Spec = Spec::new("O:o:", &["init-file", "rcfile"]);

fn posix_shell(args: &[String], ctx: &mut Ctx<'_>) {
    let inline = args
        .iter()
        .position(|arg| arg.starts_with('-') && !arg.starts_with("--") && arg.contains('c'));
    match inline {
        // More options may stand between `-c` and the command string.
        Some(index) => match options::leading(&args[index..], SHELL).operands.first() {
            Some(script) => ctx.nested(script, Dialect::Posix),
            None => ctx.raise(ShellRisk::High, "shell `-c` without a command"),
        },
        None if operands(args).next().is_some() => {
            ctx.raise(ShellRisk::Medium, "runs a shell script");
        }
        None => {
            ctx.facts.stdin_executor = true;
            ctx.raise(ShellRisk::Medium, "starts a shell");
        }
    }
}

fn powershell(args: &[String], ctx: &mut Ctx<'_>) {
    let lower: Vec<String> = args.iter().map(|arg| arg.to_ascii_lowercase()).collect();
    if lower
        .windows(2)
        .any(|pair| pair[0].starts_with("-ex") && pair[1] == "bypass")
    {
        ctx.raise(ShellRisk::High, "bypasses the PowerShell execution policy");
    }
    let encoded = lower.iter().any(|arg| {
        arg == "-e"
            || arg == "-ec"
            || (arg.len() >= 3 && "-encodedcommand".starts_with(arg.as_str()))
    });
    if encoded {
        ctx.acc.decoder = true;
        ctx.acc.evaluator = true;
        ctx.raise(
            ShellRisk::High,
            "runs an encoded (obfuscated) PowerShell command",
        );
        return;
    }
    let command = lower
        .iter()
        .position(|arg| arg.len() >= 2 && "-command".starts_with(arg.as_str()));
    if let Some(index) = command {
        ctx.nested(&args[index + 1..].join(" "), Dialect::PowerShell);
        return;
    }
    if lower
        .iter()
        .any(|arg| arg.len() >= 2 && "-file".starts_with(arg.as_str()))
    {
        ctx.raise(ShellRisk::Medium, "runs a PowerShell script");
        return;
    }
    // Windows PowerShell treats leading positional text as a command.
    const WITH_VALUE: [&str; 8] = [
        "-executionpolicy",
        "-windowstyle",
        "-outputformat",
        "-inputformat",
        "-configurationname",
        "-workingdirectory",
        "-version",
        "-settingsfile",
    ];
    let mut positional = Vec::new();
    let mut skip_value = false;
    for (arg, lowered) in args.iter().zip(&lower) {
        if skip_value {
            skip_value = false;
        } else if lowered.starts_with('-') {
            skip_value = lowered.len() >= 3
                && WITH_VALUE
                    .iter()
                    .any(|name| name.starts_with(lowered.as_str()));
        } else {
            positional.push(arg.as_str());
        }
    }
    if positional.is_empty() {
        ctx.facts.stdin_executor = true;
        ctx.raise(ShellRisk::Medium, "starts PowerShell");
    } else {
        ctx.nested(&positional.join(" "), Dialect::PowerShell);
    }
}

/// Script interpreters: inline code, script files, and stdin execution.
pub(super) fn interpreters(program: &str, args: &[String], ctx: &mut Ctx<'_>) -> bool {
    const INTERPRETERS: [&str; 18] = [
        "python",
        "python3",
        "py",
        "node",
        "deno",
        "perl",
        "ruby",
        "php",
        "lua",
        "rscript",
        "osascript",
        "wscript",
        "cscript",
        "mshta",
        "rundll32",
        "regsvr32",
        "tclsh",
        "groovy",
    ];
    if !INTERPRETERS.contains(&program) && !program.starts_with("python3.") {
        return false;
    }
    if matches!(program, "mshta" | "rundll32" | "regsvr32") {
        ctx.raise(ShellRisk::High, "runs code through a system binary proxy");
        return true;
    }
    if let Some(index) = args.iter().position(|arg| arg == "-m") {
        let module = args.get(index + 1).map(String::as_str).unwrap_or_default();
        let rest = args.get(index + 2..).unwrap_or_default();
        if module == "pip" {
            packages::pip_like("pip", rest, ctx);
        } else if module == "http.server" {
            ctx.acc.network();
            ctx.raise(ShellRisk::Medium, "serves files over HTTP");
        } else {
            ctx.raise(ShellRisk::Medium, "runs a script module");
        }
        return true;
    }
    let inline = args.iter().position(|arg| {
        matches!(
            arg.as_str(),
            "-c" | "-e" | "-E" | "--eval" | "-p" | "--print" | "-r" | "--command"
        )
    });
    if let Some(index) = inline {
        ctx.acc.evaluator = true;
        let code = args
            .get(index + 1)
            .map(|code| code.to_ascii_lowercase())
            .unwrap_or_default();
        ctx.raise(ShellRisk::Medium, "runs inline code");
        if code.contains("base64") || code.contains("b64decode") || code.contains("fromcharcode") {
            ctx.acc.decoder = true;
        }
        if [
            "system(",
            "subprocess",
            "child_process",
            "os.remove",
            "rmtree",
            "unlink",
        ]
        .iter()
        .any(|marker| code.contains(marker))
        {
            ctx.raise(
                ShellRisk::High,
                "inline code runs commands or deletes files",
            );
        }
        return true;
    }
    if operands(args).next().is_some() {
        ctx.raise(ShellRisk::Medium, "runs a script");
    } else {
        ctx.facts.stdin_executor = true;
        ctx.acc.evaluator = true;
        ctx.raise(ShellRisk::Medium, "starts an interpreter");
    }
    true
}
