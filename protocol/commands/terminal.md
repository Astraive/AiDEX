# `terminal.*`

Interactive terminals: the user's own shell in a workspace folder.

Transport, error codes and the other domains are in [README.md](README.md).

**A terminal is a normal shell of the user. It is not sandboxed.** It starts in
the folder of a workspace and is not kept inside it: programs in it have the
rights, the files and the network of the user. Policy, approvals, privacy modes
and the offline switch do not apply to what is typed. A client therefore opens a
terminal, and writes to one, only because the user did something. Agents have no
tool for terminals and cannot read or write one in this version. What an agent
runs goes through `tool.*` ([tools.md](tools.md)).

| Method | Params | Result |
| --- | --- | --- |
| `terminal.open` | `{workspace_id?, cols, rows}` (id or name; without it the selected workspace) | `Terminal`; starts the user's shell in the folder of the workspace |
| `terminal.write` | `{terminal_id, data}` (at most 256 KiB of text, as typed: Enter is `\r`) | `{}` once the input is queued, in the order of the calls |
| `terminal.resize` | `{terminal_id, cols, rows}` (2 to 1000 columns, 1 to 1000 rows) | `Terminal` |
| `terminal.list` | none | `{terminals: [Terminal...]}`, in the order they were opened |
| `terminal.attach` | `{terminal_id, after?}` (`after` is the `seq` of the last output the client has; without it, all that is kept) | Stream; initial `{terminal: Terminal, seq}`. `terminal.output` notifications `{from, seq, data}`, then one `terminal.exited` `{seq, exit}`, after which the stream ends |
| `terminal.close` | `{terminal_id}` | `{terminal_id}` once the shell and everything that was started in it have ended; the terminal is then gone from the list |

`Terminal` is `{id, workspace_id, shell, cols, rows, status: "running"|"exited", exit: {code: int|null, signal: string|null}|null, opened_at, seq}`. `shell` is the name of the shell, such as `zsh`, and `exit` says how it ended (`null` while it runs).

## Output

- `data` is text: a character that a program writes in parts arrives whole, and
  bytes that are no UTF-8 arrive as U+FFFD.
- `seq` counts the UTF-8 bytes of all output so far, so `from` of a piece is the
  `seq` of the one before. A client that lost its connection attaches again with
  the last `seq` it handled and gets what it missed, once and in order.
- The daemon keeps the latest 5,000 lines, 8 MiB at most. `from` is later than the
  `seq` before when output in between is gone; the client then clears its screen
  and goes on from there. An attached client misses output only when it is more
  than 8 MiB behind. One that reads too slowly for its connection is disconnected as
  from every stream (`slow_consumer`) and attaches again.
- Output up to the `seq` of the initial result is a replay. A client must not send
  what its terminal emulator answers to a question in it: the program has asked
  long ago.
- Several clients can attach to one terminal. Its size is the one set last.
- Output and input are only in memory and on their way to the client. They are in
  no event, no log and no file on the drive.

## The shell

It is the user's login shell; on Windows PowerShell, or else Windows PowerShell.
It gets the environment the daemon was started with, without any variable of
AiDEX and without any whose name looks like a credential, so no secret of the
vault and no capability of the daemon is in it. `AIDEX_TERMINAL` holds the id of
the terminal.

## The end

A terminal ends when its shell ends, with `terminal.close`, and with all others on
`emergency.stop` (whose report counts them), when the drive is removed, and when
the daemon stops. Locking the vault or removing the workspace from the list does
not end it. Whatever was started in it ends too, also when it was detached with
`nohup` or `setsid`. Closing a terminal gives programs a second to end on their
own. One that ended by itself stays in the list, with its output, until it is
closed or makes room for a new one: 16 are kept.

A program of another user, such as one started with `sudo`, may not let itself be
ended. `terminal.close` then fails with `still_running` and the terminal stays in
the list.

On Linux a program that detached itself and dropped its environment may go on, and
on macOS any that detached itself. Nothing reports it.
[`crates/terminal`](../../crates/terminal/README.md) says what each system can
tell.

## Errors

| `data.reason` | Code | When |
| --- | --- | --- |
| `terminal_not_found` | `not_found` | No terminal has this id |
| `invalid_size` | `invalid_argument` | `cols` or `rows` is out of range |
| `invalid_sequence` | `invalid_argument` | `after` is no `seq` of this terminal |
| `terminal_exited` | `conflict` | Writing to or resizing a terminal whose shell has ended |
| `too_many_terminals` | `conflict` | 16 terminals are running |
| `still_running` | `conflict` | Something in the terminal could not be ended |
| `input_full` | `unavailable` | 1 MiB of input waits for a program that does not read |
| `cannot_start` | `unavailable` | The shell could not be started |
| `stopping` | `unavailable` | The daemon is stopping |
| `emergency_stop` | `policy_denied` | `terminal.open` while an emergency stop is in effect |
