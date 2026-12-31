// Mirrors the `terminal.*` methods in crates/aidexd/src/methods/terminal.rs
// (protocol/commands/terminal.md). A terminal is the user's own shell and is not sandboxed, so an app
// opens one, and writes to one, only because the user did something.

/** How a shell ended: with a code, or by a signal such as `Killed`. */
export type TerminalExit = { code: number | null; signal: string | null };

export type Terminal = {
  id: string;
  workspace_id: string;
  /** Name of the shell, such as `zsh`. */
  shell: string;
  cols: number;
  rows: number;
  status: "running" | "exited";
  /** `null` while the shell runs. */
  exit: TerminalExit | null;
  opened_at: string;
  /** The UTF-8 bytes of all output so far. */
  seq: number;
};

/** Params of `terminal.open`: 2 to 1000 columns and 1 to 1000 rows. */
export type TerminalOpenParams = {
  /** Id or name; the selected workspace without it. */
  workspace_id?: string;
  cols: number;
  rows: number;
};

/**
 * Params of the `terminal.attach` stream (`subscribe`). `after` is the `seq` of the last output the
 * client has; without it the stream begins with all output that is kept.
 */
export type TerminalAttachParams = { terminal_id: string; after?: number };

/**
 * Initial `data` of `terminal.attach`. Output up to `seq` was written before: what the terminal
 * emulator answers to a question in it must not be sent.
 */
export type TerminalAttached = { terminal: Terminal; seq: number };

/**
 * A piece of output: the text after the place `from`, up to `seq`. `from` is the `seq` of the piece
 * before, or later when output in between is gone; the client then clears its screen.
 */
export type TerminalOutput = { from: number; seq: number; data: string };

/** The last notification of the stream: the shell and everything started in it have ended. */
export type TerminalExited = { seq: number; exit: TerminalExit };

/** The notifications of a `terminal.attach` stream (`onData`'s `data` and `method`). */
export type TerminalStreamNotification =
  | { method: "terminal.output"; data: TerminalOutput }
  | { method: "terminal.exited"; data: TerminalExited };
