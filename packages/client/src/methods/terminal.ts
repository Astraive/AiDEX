import type { Terminal, TerminalOpenParams } from "../dto/terminal";

/** Terminals of the user in a workspace. The stream `terminal.attach` goes through `subscribe`. */
export type TerminalMethods = {
  "terminal.open": { params: TerminalOpenParams; result: Terminal };
  /** Input as typed (Enter is `\r`), at most 256 KiB. Wait for one call before the next. */
  "terminal.write": { params: { terminal_id: string; data: string }; result: Record<never, never> };
  "terminal.resize": {
    params: { terminal_id: string; cols: number; rows: number };
    result: Terminal;
  };
  "terminal.list": { params: undefined; result: { terminals: Terminal[] } };
  /** Ends the shell and everything that was started in it, which can take a few seconds. */
  "terminal.close": { params: { terminal_id: string }; result: { terminal_id: string } };
};
