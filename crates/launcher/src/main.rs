//! `AiDEX.exe` / `aidex`: the portable drive-root launcher. It locates the drive from
//! its own path, verifies the drive manifest and the active bundle's critical binaries,
//! and only then runs the bundle's `aidex` CLI with the caller's arguments, or opens its
//! desktop when there are none.

mod console;
mod error;
mod info;
mod launch;
mod locate;

use std::process::ExitCode;

use launch::Mode;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let opened = args.is_empty();
    if opened {
        console::announce();
    }
    let result = Mode::parse(args).and_then(|mode| match mode {
        Mode::Run(args) => launch::run(args),
        Mode::Info(scope) => info::print(scope).map(|()| 0),
    });
    match result {
        // Windows exit codes are 32-bit; pass the CLI's code through unchanged.
        Ok(code) => std::process::exit(code),
        Err(error) => {
            error.report();
            if opened {
                console::hold();
            }
            ExitCode::from(u8::try_from(error.code).unwrap_or(1))
        }
    }
}
