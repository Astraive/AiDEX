import type {
  Terminal,
  TerminalAttached,
  TerminalAttachParams,
  TerminalExit,
  TerminalStreamNotification,
} from "../../dto/terminal";
import type { Workspace } from "../../dto/workspace";
import type { TerminalMethods } from "../../methods/terminal";
import type { WorkspaceMethods } from "../../methods/workspace";
import type { EventSink } from "../events";
import { find, refuse, type Handlers } from "../handlers";
import { requireNoStop, type DesktopState } from "./state";

const MAX_TERMINALS = 16;

/** A pretend shell: it repeats what is typed and knows `echo` and `exit`. */
type Shell = Terminal & { folder: string; output: string; line: string };

export type Terminals = {
  handlers: Handlers<TerminalMethods>;
  attach: (params: TerminalAttachParams) => { subscription: string; initial: TerminalAttached };
  /** `false` when the stream had already ended or is none of a terminal. */
  unsubscribe: (id: string) => boolean;
  /** End every terminal, as an emergency stop does. */
  endAll: () => void;
  /** End every open stream; the terminals go on. */
  endStreams: (reason: string) => void;
};

const bytes = (text: string): number => new TextEncoder().encode(text).length;

/** The output after the first `count` bytes, or `null` when there is no such place in it. */
function from(output: string, count: number): string | null {
  const encoded = new TextEncoder().encode(output);
  if (count > encoded.length) return null;
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(encoded.subarray(count));
  } catch {
    return null;
  }
}

/** The terminals of the mock drive, opened in the folders `projects` lists. */
export function createTerminals(
  state: DesktopState,
  sink: EventSink,
  projects: Handlers<WorkspaceMethods>,
): Terminals {
  let shells: Shell[] = [];
  const streams = new Map<string, Shell>();
  let opened = 0;
  let attached = 0;

  const shell = (id: string): Shell =>
    shells.find((one) => one.id === id) ??
    refuse("not_found", "this terminal does not exist or was closed", {
      reason: "terminal_not_found",
    });
  const running = (id: string): Shell => {
    const found = shell(id);
    if (found.status === "running") return found;
    return refuse("conflict", "the shell of this terminal has ended", { reason: "terminal_exited" });
  };
  const checkSize = (cols: number, rows: number) => {
    if (cols < 2 || cols > 1000 || rows < 1 || rows > 1000)
      refuse("invalid_argument", "a terminal has 2 to 1000 columns and 1 to 1000 rows", {
        reason: "invalid_size",
      });
  };
  const workspace = (reference?: string): Workspace => {
    const { workspaces = [], selected = null } = projects["workspace.list"]?.(undefined) ?? {};
    const wanted = reference ?? selected;
    if (wanted === null) return refuse("invalid_params", "no workspace given and none is selected");
    const found = find(workspaces, ({ id, name }) => id === wanted || name === wanted, "workspace");
    if (found.availability.state === "available") return found;
    return refuse("unavailable", `workspace \`${found.name}\` is unavailable`);
  };
  const view = ({ folder: _, output: _output, line: _line, ...terminal }: Shell): Terminal => terminal;

  const send = (target: Shell, { method, data }: TerminalStreamNotification) => {
    for (const [subscription, one] of streams)
      if (one === target) sink.notification({ subscription, method, data });
  };
  const print = (target: Shell, data: string) => {
    const before = target.seq;
    target.output += data;
    target.seq += bytes(data);
    send(target, { method: "terminal.output", data: { from: before, seq: target.seq, data } });
  };
  const endStream = (subscription: string, reason = "completed") => {
    streams.delete(subscription);
    sink.ended({ subscription, reason });
  };
  const end = (target: Shell, exit: TerminalExit) => {
    if (target.status === "exited") return;
    target.status = "exited";
    target.exit = exit;
    send(target, { method: "terminal.exited", data: { seq: target.seq, exit } });
    for (const [subscription, one] of [...streams]) if (one === target) endStream(subscription);
  };

  const prompt = (target: Shell) => print(target, `PS ${target.folder}> `);
  const run = (target: Shell) => {
    const [command = "", ...rest] = target.line.trim().split(/\s+/);
    target.line = "";
    print(target, "\r\n");
    if (command === "exit") return end(target, { code: Number(rest[0] ?? 0), signal: null });
    if (command === "echo") print(target, `${rest.join(" ")}\r\n`);
    else if (command) print(target, `${command}: this demo has no such program\r\n`);
    prompt(target);
  };
  const type = (target: Shell, key: string) => {
    if (target.status === "exited") return;
    if (key === "\r") run(target);
    else if (key === "\x7f") {
      if (!target.line) return;
      target.line = [...target.line].slice(0, -1).join("");
      print(target, "\b \b");
    } else if (key === "\x03") {
      target.line = "";
      print(target, "^C\r\n");
      prompt(target);
    } else if (key >= " ") {
      target.line += key;
      print(target, key);
    }
  };

  return {
    handlers: {
      "terminal.open": ({ workspace_id, cols, rows }) => {
        checkSize(cols, rows);
        const { id, root } = workspace(workspace_id);
        requireNoStop(state);
        if (shells.length >= MAX_TERMINALS) {
          const ended = shells.find(({ status }) => status === "exited");
          if (!ended)
            return refuse("conflict", `${MAX_TERMINALS} terminals are open; close one to open another`, {
              reason: "too_many_terminals",
            });
          shells = shells.filter((one) => one !== ended);
        }
        const created: Shell = {
          id: `term_${++opened}`,
          workspace_id: id,
          shell: "pwsh",
          cols,
          rows,
          status: "running",
          exit: null,
          opened_at: new Date().toISOString(),
          seq: 0,
          folder: root.path,
          output: "",
          line: "",
        };
        shells = [...shells, created];
        prompt(created);
        return view(created);
      },
      "terminal.write": ({ terminal_id, data }) => {
        const target = running(terminal_id);
        for (const key of data) type(target, key);
        return {};
      },
      "terminal.resize": ({ terminal_id, cols, rows }) => {
        checkSize(cols, rows);
        return view(Object.assign(running(terminal_id), { cols, rows }));
      },
      "terminal.list": () => ({ terminals: shells.map(view) }),
      "terminal.close": ({ terminal_id }) => {
        const target = shell(terminal_id);
        end(target, { code: null, signal: "Hangup" });
        shells = shells.filter((one) => one !== target);
        return { terminal_id };
      },
    },
    attach({ terminal_id, after = 0 }) {
      const target = shell(terminal_id);
      const { seq } = target;
      const data = from(target.output, after);
      if (data === null)
        return refuse(
          "invalid_argument",
          `\`after\` must be a \`seq\` of this terminal (the latest is ${seq})`,
          { reason: "invalid_sequence" },
        );
      const subscription = `term-sub-${++attached}`;
      const notify = ({ method, data }: TerminalStreamNotification) =>
        sink.notification({ subscription, method, data });
      if (data) notify({ method: "terminal.output", data: { from: after, seq, data } });
      streams.set(subscription, target);
      if (target.exit) {
        notify({ method: "terminal.exited", data: { seq, exit: target.exit } });
        endStream(subscription);
      }
      return { subscription, initial: { terminal: view(target), seq } };
    },
    unsubscribe: (id) => streams.delete(id),
    endAll: () => {
      for (const target of shells) end(target, { code: null, signal: "Killed" });
    },
    endStreams: (reason) => {
      for (const subscription of [...streams.keys()]) endStream(subscription, reason);
    },
  };
}
