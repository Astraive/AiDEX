// Plain descriptions of the coding tools (workspace files, Git, commands, sub-agents): what was done,
// to what, and how it went, from a call's arguments and the result text history stores. Pure functions.
import { jsonStringField, parseJson } from "./jsonText";

/** Workspace tools (`crates/tools` ids with `_` for `.`) and the engine's sub-agent tools. */
export const CODING_TOOL_NAMES = [
  "fs_delete",
  "fs_glob",
  "fs_list",
  "fs_patch",
  "fs_read",
  "fs_search",
  "fs_write",
  "git_branch",
  "git_commit",
  "git_diff",
  "git_log",
  "git_push",
  "git_show",
  "git_status",
  "shell_exec",
  "agent_spawn",
  "agent_result",
  "agent_orchestrate",
] as const;

export type CodingToolName = (typeof CODING_TOOL_NAMES)[number];

export function isCodingTool(name: string): name is CodingToolName {
  return (CODING_TOOL_NAMES as readonly string[]).includes(name);
}

/** What a call without a result means: still running, not begun, ended without one, or not on this history page. */
export type PendingState = "running" | "queued" | "missing" | "unknown";

export type ToolResultInput = {
  /** Result text as stored (maybe a cut-off excerpt); undefined while there is none. */
  text: string | undefined;
  pending: PendingState;
};

export type ToolStatus = "running" | "pending" | "completed" | "failed";

export type ToolDescription = {
  /** "Read", "Editing", "Ran command". */
  title: string;
  /** The file, command, branch, or task it worked on. */
  target: string | null;
  status: ToolStatus;
  /** Words for a failure: "Exit 1", "Denied", "Timed out". */
  statusText?: string;
  /** Exit code of a command; null for other tools and commands without one. */
  exitCode: number | null;
  /** Short results: "+5 −5", "2 entries", "214 ms". */
  facts: string[];
};

/** One block of a call's detail: monospace text under a heading. */
export type ToolSection = { title: string; text: string; language?: string };
export type ToolDetail = { sections: ToolSection[]; notes: string[] };

type Fields = Record<string, unknown>;

const asObject = (value: unknown): Fields | null =>
  typeof value === "object" && value !== null && !Array.isArray(value) ? (value as Fields) : null;
const asString = (value: unknown): string | null => (typeof value === "string" ? value : null);
const asNumber = (value: unknown): number | null => (typeof value === "number" ? value : null);
const asList = (value: unknown): Fields[] =>
  Array.isArray(value) ? value.map(asObject).filter((item): item is Fields => item !== null) : [];
const asStrings = (value: unknown): string[] =>
  Array.isArray(value) ? value.filter((item): item is string => typeof item === "string") : [];

export const count = (amount: number, one: string, many = `${one}s`): string =>
  `${amount} ${amount === 1 ? one : many}`;

export const lineStats = (additions: number, deletions: number): string => `+${additions} −${deletions}`;

function firstLine(text: string): string {
  const lines = text.trim().split("\n");
  return lines.length > 1 ? `${lines[0]} …` : lines[0];
}

/** An argument as a shell would need it written, so separate arguments stay visibly separate. */
function quoteArgument(argument: string): string {
  return /^[A-Za-z0-9_\-./:=@%+,\\]+$/.test(argument) ? argument : `'${argument.replace(/'/g, "'\\''")}'`;
}

/** The command line of `shell_exec` arguments; null when they name no command. */
export function commandLine(args: unknown): string | null {
  const input = asObject(args);
  if (!input) return null;
  if (input.shell === true) return asString(input.command);
  const program = asString(input.program);
  return program ? [program, ...asStrings(input.args)].map(quoteArgument).join(" ") : null;
}

/** A top-level argument, also read from a cut-off excerpt. */
const argument = (args: string, field: string): string | null => jsonStringField(args, field);

/** What the call works on, from its arguments alone. */
function targetOf(name: CodingToolName, args: string, input: Fields): string | null {
  switch (name) {
    case "fs_read":
    case "fs_write":
    case "fs_patch":
    case "fs_delete":
      return argument(args, "path");
    case "fs_list":
      return argument(args, "path") || "project root";
    case "fs_glob":
    case "fs_search": {
      const pattern = argument(args, "pattern");
      const path = argument(args, "path");
      return pattern === null ? path : path ? `${pattern} in ${path}` : pattern;
    }
    case "git_status":
      return asStrings(input.paths).join(", ") || null;
    case "git_diff": {
      const mode = argument(args, "mode");
      if (mode === "staged") return "staged changes";
      return argument(args, "rev") ?? "working tree";
    }
    case "git_log":
    case "git_show":
      return argument(args, "rev");
    case "git_branch":
      return null;
    case "git_commit": {
      const message = argument(args, "message");
      return message === null ? null : firstLine(message);
    }
    case "git_push": {
      const branch = argument(args, "branch");
      return branch === null ? null : `${branch} to ${argument(args, "remote") ?? "origin"}`;
    }
    case "shell_exec": {
      const line = commandLine(input) ?? argument(args, "command") ?? argument(args, "program");
      return line === null ? null : firstLine(line);
    }
    case "agent_spawn": {
      const prompt = argument(args, "prompt");
      return prompt === null ? null : firstLine(prompt);
    }
    case "agent_result":
      return null;
    case "agent_orchestrate": {
      const tasks = asList(input.nodes).length;
      return tasks ? count(tasks, "task") : null;
    }
  }
}

/** [while running, once done, when it did not happen] */
const titles: Record<CodingToolName, readonly [string, string, string]> = {
  fs_delete: ["Deleting", "Deleted", "Delete"],
  fs_glob: ["Finding files", "Found files", "Find files"],
  fs_list: ["Listing", "Listed", "List"],
  fs_patch: ["Editing", "Edited", "Edit"],
  fs_read: ["Reading", "Read", "Read"],
  fs_search: ["Searching for", "Searched for", "Search for"],
  fs_write: ["Writing", "Wrote", "Write"],
  git_branch: ["Listing branches", "Listed branches", "List branches"],
  git_commit: ["Committing", "Committed", "Commit"],
  git_diff: ["Reading changes", "Read changes", "Read changes"],
  git_log: ["Reading Git history", "Read Git history", "Read Git history"],
  git_push: ["Pushing", "Pushed", "Push"],
  git_show: ["Reading commit", "Read commit", "Read commit"],
  git_status: ["Checking Git status", "Checked Git status", "Check Git status"],
  shell_exec: ["Running", "Ran", "Run"],
  agent_spawn: ["Starting sub-agent", "Started sub-agent", "Start sub-agent"],
  agent_result: ["Checking sub-agent", "Checked sub-agent", "Check sub-agent"],
  agent_orchestrate: ["Planning sub-agent tasks", "Planned sub-agent tasks", "Plan sub-agent tasks"],
};

/** Results the harness writes in place of a tool's output. */
const textFailures: readonly [prefix: string, words: string][] = [
  ["Tool execution denied by user.", "Denied"],
  ["Tool refused:", "Refused"],
  ["Tool failed:", "Failed"],
  ["The MCP tool reported an error:", "Error"],
  ["Tool execution did not complete successfully.", "Interrupted"],
  ["Tool interrupted or approval expired", "Interrupted"],
];

/** The words for a result the harness wrote itself (denied, refused, interrupted); null otherwise. */
export function textFailure(text: string): string | null {
  const start = text.trimStart();
  return textFailures.find(([prefix]) => start.startsWith(prefix))?.[1] ?? null;
}

type Result = {
  /** The tool's own output: an envelope's `content`, or the whole object. */
  output: Fields | null;
  files: Fields[];
  warnings: string[];
  /** Set when the call did not happen or did not finish. */
  failure: string | null;
  /** A failure's explanation. */
  message: string | null;
  /** The text is a cut-off excerpt, so `output` could not be read. */
  partial: boolean;
};

function readResult(text: string): Result {
  const empty: Result = { output: null, files: [], warnings: [], failure: null, message: null, partial: false };
  const words = textFailure(text);
  if (words) return { ...empty, failure: words, message: text.trim() };
  const parsed = asObject(parseJson(text));
  if (!parsed) {
    const cut = text.trimStart().startsWith("{");
    return { ...empty, partial: cut, message: cut ? null : text.trim() };
  }
  if (parsed.is_error === true)
    return {
      ...empty,
      failure: parsed.effect === "not_started" ? "Not run" : "Failed",
      message: asString(parsed.message),
    };
  const diff = asObject(parsed.diff_stats) ?? asObject(parsed.diff);
  return {
    ...empty,
    output: asObject(parsed.content) ?? parsed,
    files: asList(diff?.files),
    warnings: asStrings(parsed.warnings),
  };
}

/** A number in a cut-off result; quotes inside output strings are escaped, so they never match. */
function excerptNumber(text: string, field: string): number | null {
  const match = new RegExp(`(?<!\\\\)"${field}"\\s*:\\s*(-?\\d+)`).exec(text);
  return match ? Number(match[1]) : null;
}

type Outcome = Pick<ToolDescription, "status" | "statusText" | "exitCode" | "facts"> & {
  /** The tool ran to an end (a command that exits non-zero did). */
  happened: boolean;
};

function commandOutcome(output: Fields | null, text: string): Outcome {
  const exitCode = output ? asNumber(output.exit_code) : excerptNumber(text, "exit_code");
  const duration = output ? asNumber(output.duration_ms) : excerptNumber(text, "duration_ms");
  const timedOut = output ? output.timed_out === true : /(?<!\\)"timed_out"\s*:\s*true/.test(text);
  const signal = output ? asNumber(output.signal) : excerptNumber(text, "signal");
  const facts = [
    exitCode === 0 ? "exit 0" : null,
    duration === null ? null : duration < 1000 ? `${duration} ms` : `${(duration / 1000).toFixed(1)} s`,
  ].filter((fact): fact is string => fact !== null);
  const failed = timedOut
    ? "Timed out"
    : exitCode !== null && exitCode !== 0
      ? `Exit ${exitCode}`
      : signal !== null
        ? `Stopped by signal ${signal}`
        : null;
  return failed
    ? { status: "failed", statusText: failed, exitCode, facts, happened: true }
    : { status: "completed", exitCode, facts, happened: true };
}

const childStatus: Record<string, string> = {
  queued: "queued",
  pending: "waiting",
  running: "still working",
  waiting_approval: "waiting for approval",
  completed: "finished",
  failed: "failed",
  cancelled: "cancelled",
  interrupted: "interrupted",
};

function factsOf(name: CodingToolName, result: Result): string[] {
  const output = result.output;
  if (!output) return [];
  const more = output.truncated === true ? "+" : "";
  const listed = (field: string, one: string, many?: string) => {
    if (!Array.isArray(output[field])) return [];
    const amount = (output[field] as unknown[]).length;
    return [more ? `${amount}${more} ${many ?? `${one}s`}` : count(amount, one, many)];
  };
  switch (name) {
    case "fs_write":
    case "fs_patch": {
      if (output.changed === false) return ["no change"];
      const additions = asNumber(output.additions);
      const deletions = asNumber(output.deletions);
      return additions === null || deletions === null ? [] : [lineStats(additions, deletions)];
    }
    case "fs_delete": {
      const files = asNumber(output.files_deleted);
      return files === null ? [] : [count(files, "file")];
    }
    case "fs_read": {
      if (output.binary === true) return ["binary file"];
      const start = asNumber(output.start_line);
      const end = asNumber(output.end_line);
      if (start === null || end === null || end === 0) return [];
      return [start === 1 && !more ? count(end, "line") : `lines ${start}–${end}`];
    }
    case "fs_list":
      return listed("entries", "entry", "entries");
    case "fs_glob":
      return listed("matches", "file");
    case "fs_search":
      return listed("matches", "match", "matches");
    case "git_status":
      return listed("entries", "changed file");
    case "git_diff":
    case "git_show":
      return listed("files", "file");
    case "git_log":
      return listed("commits", "commit");
    case "git_branch":
      return listed("branches", "branch", "branches");
    case "git_commit": {
      const oid = asString(output.oid);
      return oid ? [oid.slice(0, 8)] : [];
    }
    case "agent_result": {
      const status = asString(output.status);
      return status ? [childStatus[status] ?? status] : [];
    }
    case "agent_orchestrate": {
      const tasks = asNumber(output.task_count);
      return tasks === null ? [] : [count(tasks, "task")];
    }
    default:
      return [];
  }
}

function outcomeOf(name: CodingToolName, { text, pending }: ToolResultInput): Outcome {
  const none = { exitCode: null, facts: [] as string[] };
  if (text === undefined) {
    if (pending === "running") return { status: "running", ...none, happened: false };
    if (pending === "queued") return { status: "pending", ...none, happened: false };
    if (pending === "missing") return { status: "failed", statusText: "No result", ...none, happened: false };
    return { status: "completed", ...none, happened: false };
  }
  const result = readResult(text);
  if (result.failure) return { status: "failed", statusText: result.failure, ...none, happened: false };
  if (name === "shell_exec") return commandOutcome(result.output, text);
  const childFailed = name === "agent_result" && ["failed", "cancelled"].includes(String(result.output?.status));
  return {
    status: childFailed ? "failed" : "completed",
    statusText: childFailed ? "Sub-agent failed" : undefined,
    exitCode: null,
    facts: factsOf(name, result),
    happened: true,
  };
}

/** A call's one-line description: title, target, status, and exit code. */
export function describeTool(
  call: { name: CodingToolName; arguments: string },
  result: ToolResultInput,
): ToolDescription {
  const input = asObject(parseJson(call.arguments)) ?? {};
  const { happened, ...outcome } = outcomeOf(call.name, result);
  const [running, done, base] = titles[call.name];
  const title = outcome.status === "running" ? running : happened ? done : base;
  return { title, target: targetOf(call.name, call.arguments, input), ...outcome };
}

const lines = (rows: Fields[], line: (row: Fields) => string): string => rows.map(line).join("\n");
const str = (row: Fields, field: string): string => asString(row[field]) ?? "";

function commitLine(commit: Fields): string {
  return [str(commit, "oid").slice(0, 8), str(commit, "subject"), str(commit, "author_name")]
    .filter(Boolean)
    .join("  ");
}

function section(title: string, text: string | null, language?: string): ToolSection[] {
  return text ? [{ title, text, language }] : [];
}

function outputSections(name: CodingToolName, output: Fields, files: Fields[]): ToolSection[] {
  switch (name) {
    case "fs_read":
      return section(str(output, "path") || "Content", asString(output.content));
    case "fs_list":
      return section("Entries", lines(asList(output.entries), (entry) =>
        `${str(entry, "path")}${entry.kind === "directory" || entry.kind === "dir" ? "/" : ""}`));
    case "fs_glob":
      return section("Files", lines(asList(output.matches), (entry) => str(entry, "path")));
    case "fs_search":
      return section("Matches", lines(asList(output.matches), (match) =>
        `${str(match, "path")}:${asNumber(match.line) ?? ""}  ${str(match, "text")}`));
    case "fs_write":
    case "fs_patch":
    case "fs_delete":
      return section("Changed files", lines(files, (file) =>
        `${str(file, "path")}  ${lineStats(asNumber(file.additions) ?? 0, asNumber(file.deletions) ?? 0)}`));
    case "git_status": {
      const branch = asObject(output.branch);
      return [
        ...section("Branch", asString(branch?.head)),
        ...section("Changed files", lines(asList(output.entries), (entry) =>
          `${str(entry, "index")}${str(entry, "worktree")}  ${str(entry, "path")}`)),
      ];
    }
    case "git_diff":
      return section("Changes", asString(output.diff), "diff");
    case "git_show": {
      const commit = asObject(output.commit);
      return [
        ...section("Commit", commit ? commitLine(commit) : null),
        ...section("Message", asString(output.body)),
        ...section("Changes", asString(output.diff), "diff"),
      ];
    }
    case "git_log":
      return section("Commits", lines(asList(output.commits), commitLine));
    case "git_branch":
      return section("Branches", lines(asList(output.branches), (branch) =>
        `${branch.current === true ? "* " : "  "}${str(branch, "name")}`));
    case "git_commit":
      return section("Files", asStrings(output.paths).join("\n"));
    case "git_push":
      return section("Report", asStrings(output.report).join("\n"));
    case "shell_exec":
      return [
        ...section("Output", asString(output.stdout)),
        ...section("Error output", asString(output.stderr)),
      ];
    case "agent_spawn":
    case "agent_orchestrate":
      return [];
    case "agent_result":
      return section("Result", asString(output.content));
  }
}

/** The input worth reading in full: a command, a commit message, a sub-agent's task. */
function inputSections(name: CodingToolName, args: string, input: Fields): ToolSection[] {
  switch (name) {
    case "shell_exec":
      return section("Command", commandLine(input) ?? argument(args, "command"));
    case "git_commit":
      return section("Message", argument(args, "message"));
    case "agent_spawn":
      return section("Task", argument(args, "prompt"));
    case "agent_orchestrate":
      return section("Tasks", lines(asList(input.nodes), (node) => `${str(node, "role")}: ${str(node, "prompt")}`));
    default:
      return [];
  }
}

/** What an expanded call shows: its input, its output or failure, and what was left out. */
export function toolDetail(name: CodingToolName, args: string, text: string | undefined): ToolDetail {
  const input = asObject(parseJson(args)) ?? {};
  const sections = inputSections(name, args, input);
  const notes: string[] = [];
  if (text === undefined) return { sections, notes };
  const result = readResult(text);
  if (result.message) sections.push({ title: result.failure ? "Why" : "Result", text: result.message });
  if (result.output) sections.push(...outputSections(name, result.output, result.files));
  if (result.partial) notes.push("This result was cut off. Open the raw result to see what is stored.");
  const output = result.output;
  if (output && (output.truncated === true || output.stdout_truncated === true || output.stderr_truncated === true))
    notes.push("Only part of the output was kept.");
  notes.push(...result.warnings);
  return { sections, notes };
}
