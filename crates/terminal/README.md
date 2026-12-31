# aidex-terminal

Interactive terminals of the local user: a shell on a pseudo-terminal, the
latest of its output, and the end of everything that was started in it. The
daemon serves it as `terminal.*` (`protocol/commands/terminal.md`).

## A terminal is not a sandbox

A terminal is the user's normal shell. It has the user's rights, files and
network, it is not confined to the workspace folder it starts in, and neither
the policy nor the approvals of AiDEX judge what is typed. Only a user's action
opens one or writes to one: agents have no tool for it, and in this version no
way to read one. A program with the user's own rights is not kept away from a
terminal, as it is not from the user's other programs.

## Contract

- `Terminals::open` starts the login shell in the workspace folder (on Windows
  PowerShell, or else Windows PowerShell). At most `MAX_TERMINALS` (16) are kept;
  one that has ended makes room for a new one.
- The shell gets the environment AiDEX was started with, without variables named
  `AIDEX*` and without any whose name looks like a credential
  (`aidex_sandbox::is_secret_like`), except the ones that only say where the
  desktop session and the SSH agent listen. `AIDEX_TERMINAL` holds the
  terminal's id.
- Output is text. A character that arrives in parts is put together, and bytes
  that are no UTF-8 become U+FFFD. A place in it (`seq`) is the number of bytes of
  text before it, so a client that attaches after the last `seq` it read gets
  what it missed, once and in order.
- The scrollback keeps 5,000 lines and 8 MiB, whichever is less. Lines an attached
  client has not read yet wait within the 8 MiB. When output was dropped before a
  client read it, `from` of the next piece is later than the `seq` before.
- Input is queued, 1 MiB at most, so that a program that does not read holds
  nobody up. Only `Terminals::write` types: nothing is entered when a terminal ends.
- Output and input stay in memory. This crate writes no file and no log.

## The end

A terminal ends with its shell, when it is closed, and when all are ended (an
emergency stop, a removed drive, the end of the daemon). Everything that was
started in it ends too, also what was detached with `nohup` or `setsid`; a
program that should outlive the terminal must be started elsewhere.

- `End::Hangup` tells the programs first and gives them a second. `End::Kill`
  does not.
- Linux and macOS: the shell's session, whatever descends from it, and (Linux)
  whatever carries the terminal's id in its environment, looked for until
  nothing is left. A program of another user, such as one started with `sudo`,
  only gets the system's hangup; when it goes on, closing says so and the
  terminal stays in the list.
- A program that detached itself *and* lost the program that started it before the
  terminal was closed is known only by that id. Without it, it goes on and nobody
  is told: on Linux when it was started with another environment (`env -i`,
  `sudo`), on macOS always, because the environment of a program is not told there.
- Windows: a job object that no member can leave and that ends its members when it
  is closed, also when the daemon crashes. On Linux and macOS a crashed daemon only
  leaves the system's hangup.

## Dependencies

`portable-pty` 0.9.0 (MIT) opens the pseudo-terminal: `openpty` on Linux and
macOS, ConPTY on Windows, which needs Windows 10 version 1809 or later.
`filedescriptor` 0.8.3 (MIT), which it is built on, duplicates the descriptor that
is written to on Linux and macOS.
