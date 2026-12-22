//! The console window Windows opens when `AiDEX.exe` is started from Explorer.
//!
//! The launcher is a console program, because a shell waits only for those and only they
//! write to its terminal. Opened without a shell it gets a window of its own, which shows
//! the check and closes when the launcher exits; a failure keeps it open to be read.

use std::io::{self, IsTerminal, Read, Write};

/// Say why the window is there while the bundle is verified.
pub fn announce() {
    if cfg!(windows) && io::stderr().is_terminal() {
        eprintln!("AiDEX launcher: verifying the installed bundle...");
    }
}

/// Keep the window open until the user has read the error above. The launcher cannot tell
/// its own window from the terminal it was typed in, so it asks in both.
pub fn hold() {
    if cfg!(windows) && io::stdin().is_terminal() && io::stderr().is_terminal() {
        wait_for_enter(&mut io::stdin(), &mut io::stderr());
    }
}

fn wait_for_enter(input: &mut impl Read, output: &mut impl Write) {
    let _ = write!(output, "Press Enter to close. ");
    let _ = output.flush();
    let mut byte = [0];
    while input.read(&mut byte).is_ok_and(|read| read == 1) && byte != *b"\n" {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_held_until_enter_or_the_end_of_input() {
        for (typed, rest) in [("x\r\nnext", "next"), ("", "")] {
            let mut input = typed.as_bytes();
            let mut output = Vec::new();
            wait_for_enter(&mut input, &mut output);
            assert_eq!(input, rest.as_bytes());
            assert_eq!(output, b"Press Enter to close. ");
        }
    }
}
