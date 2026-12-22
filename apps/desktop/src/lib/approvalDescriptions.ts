// What an approval asks for, in plain words, with the change it would make. Built only from the
// daemon's request (tool name, arguments, preview); anything it cannot show this way is marked so the
// card opens the raw request.
import type { Approval } from "@aidex/client/dto/sessions";
import { commandLine, count, lineStats, type ToolSection } from "./toolDescriptions";

export type ApprovalDiff = {
  path: string;
  /** Unified diff of the file; null when there is no text to show. */
  patch: string | null;
  additions: number;
  deletions: number;
  /** The patch stops early: show it as plain text, since line counts read from it would be wrong. */
  cut: boolean;
  /** Why the diff is missing or partial. */
  note?: string;
};

export type ApprovalDescription = {
  /** "Allow AiDEX to edit auth.ts?" */
  question: string;
  /** "edit auth.ts", for button names and confirmations. */
  action: string;
  /** Input the decision depends on: the command, its input, a commit message, where a push goes. */
  sections: ToolSection[];
  diffs: ApprovalDiff[];
  notes: string[];
  /** What makes the request riskier than it reads. */
  warnings: string[];
  /** The complete request as the daemon sent it, for the disclosure. */
  raw: string;
  /** The summary above does not show everything, so the raw request starts open. */
  rawOpen: boolean;
};

type Fields = Record<string, unknown>;

const asObject = (value: unknown): Fields | null =>
  typeof value === "object" && value !== null && !Array.isArray(value) ? (value as Fields) : null;
const asString = (value: unknown): string | null => (typeof value === "string" && value ? value : null);
const asNumber = (value: unknown): number => (typeof value === "number" ? value : 0);

const baseName = (path: string): string => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;

/** What the daemon puts where a request is too large to send (`bounded_value` in its native view). */
const PLACEHOLDER = "[truncated]";
/** It also cuts strings to 512 bytes, or up to 3 fewer to keep the last character whole. */
const CUT_STRING_BYTES = 509;

/** Whether a patch holds exactly the changed lines the daemon counted for the whole file. */
function patchMatches(patch: string, additions: number, deletions: number): boolean {
  const lines = patch.split(/\r\n|\r|\n/);
  const hunks = lines.slice(lines.findIndex((line) => line.startsWith("@@")));
  const starting = (sign: string) => hunks.filter((line) => line.startsWith(sign)).length;
  return starting("+") === additions && starting("-") === deletions;
}

/** Why a file has no patch, and whether that leaves the change fully described. */
function withoutPatch(file: Fields): { note: string; complete: boolean } {
  if (file.kind === "deleted") {
    if (file.binary === true) return { note: "This binary file will be deleted.", complete: false };
    if (file.truncated === true)
      return { note: "This file will be deleted. It is too large to show.", complete: false };
    // A folder delete lists its files without patches or line counts.
    return { note: "This file will be deleted. Its contents are not shown.", complete: true };
  }
  if (file.binary === true) return { note: "Binary file, so there is no text to compare.", complete: false };
  if (file.truncated === true) return { note: "This diff is cut short.", complete: false };
  if (file.additions === 0 && file.deletions === 0)
    return file.kind === "created" ? { note: "Empty file.", complete: true } : { note: "No lines change.", complete: true };
  return { note: "No diff was sent for this file.", complete: false };
}

/** `trimmed` is the daemon's `preview_truncated`: parts of the preview are cut or replaced. */
function readDiffs(preview: unknown, trimmed: boolean): { diffs: ApprovalDiff[]; omitted: number; complete: boolean } {
  const value = asObject(preview);
  const files = Array.isArray(value?.files) ? value.files : [];
  let complete = files.length > 0 && !trimmed;
  const diffs = files.flatMap((item): ApprovalDiff[] => {
    const sent = asObject(item);
    const file =
      sent && trimmed ? Object.fromEntries(Object.entries(sent).filter(([, field]) => field !== PLACEHOLDER)) : sent;
    const path = asString(file?.path);
    if (!file || !path) {
      complete = false;
      return [];
    }
    const patch = asString(file.unified);
    const additions = asNumber(file.additions);
    const deletions = asNumber(file.deletions);
    const cut =
      patch !== null &&
      (file.truncated === true ||
        (trimmed && new TextEncoder().encode(patch).length >= CUT_STRING_BYTES) ||
        !patchMatches(patch, additions, deletions));
    const missing = patch ? null : withoutPatch(file);
    const note = cut
      ? "This diff is cut short."
      : (missing?.note ?? (file.binary === true ? "Binary file, so there is no text to compare." : undefined));
    if (cut || file.binary === true || missing?.complete === false) complete = false;
    return [{ path, patch, additions, deletions, cut, note }];
  });
  const omitted = asNumber(value?.files_omitted);
  return { diffs, omitted, complete: complete && omitted === 0 };
}

type Plan = { action: string; sections?: ToolSection[]; warnings?: string[]; needsDiff?: boolean; complete?: boolean };

/**
 * Where a push goes (`PushDestination` in `crates/tools/src/git/remote.rs`). The call names only a remote,
 * and the repository decides where that leads, so the address is part of the question.
 */
function pushDestination(preview: Fields | null, trimmed: boolean): Pick<Plan, "sections" | "warnings" | "complete"> {
  const destination = asObject(preview?.destination);
  const resolved = asObject(destination?.resolved);
  const address = asString(resolved?.display);
  if (!address) return { warnings: ["AiDEX cannot tell where this push goes."], complete: false };
  const sections = [{ title: trimmed ? "Address (cut short)" : "Address", text: address }];
  if (destination?.external !== false)
    return {
      sections,
      warnings: ["Git settings outside this repository's config file also apply. The push stops if they lead to another address."],
      complete: false,
    };
  if (resolved?.exact !== true)
    return { sections, warnings: ["This repository's Git settings can send the push to another address."], complete: false };
  return { sections, complete: true };
}

/** The plain action for a built-in tool's arguments; null when they are not what the tool expects. */
function planNative(
  tool: string,
  args: Fields,
  preview: Fields | null,
  argsCut: boolean,
  previewCut: boolean,
): Plan | null {
  // The daemon trimmed the arguments: what is shown of them may be only the start.
  const title = (text: string) => (argsCut ? `${text} (cut short)` : text);
  const path = asString(args.path);
  const exists = Array.isArray(preview?.files) && asObject(preview.files[0])?.kind;
  switch (tool) {
    case "fs_write":
      if (!path) return null;
      return { action: `${exists === "created" ? "create" : "change"} ${baseName(path)}`, needsDiff: true };
    case "fs_patch":
      return path ? { action: `edit ${baseName(path)}`, needsDiff: true } : null;
    case "fs_delete":
      if (!path) return null;
      return {
        action: args.recursive === true ? `delete ${path} and everything in it` : `delete ${baseName(path)}`,
        needsDiff: true,
      };
    case "shell_exec": {
      const line = commandLine(args);
      if (!line) return null;
      const folder = asString(args.cwd);
      const stdin = asString(args.stdin);
      return {
        action: "run a command",
        complete: true,
        sections: [
          { title: title(folder ? `Command, run in ${folder}` : "Command"), text: line },
          ...(stdin ? [{ title: title("Input sent to the command"), text: stdin }] : []),
        ],
      };
    }
    case "git_commit": {
      const message = asString(args.message);
      const paths = Array.isArray(args.paths) ? args.paths.filter((item) => typeof item === "string") : [];
      if (!message || !paths.length) return null;
      return {
        action: argsCut ? "commit files" : `commit ${count(paths.length, "file")}`,
        complete: true,
        sections: [
          { title: title("Message"), text: message },
          { title: title("Files"), text: paths.join("\n") },
        ],
      };
    }
    case "git_push": {
      const branch = asString(args.branch);
      if (!branch) return null;
      return { action: `push ${branch} to ${asString(args.remote) ?? "origin"}`, ...pushDestination(preview, previewCut) };
    }
    case "web_fetch": {
      const url = asString(args.url);
      return url ? { action: "open a web page", complete: true, sections: [{ title: title("Address"), text: url }] } : null;
    }
    default:
      return null;
  }
}

export function describeApproval(
  approval: Pick<
    Approval,
    "tool_name" | "arguments" | "arguments_truncated" | "preview" | "preview_truncated" | "runtime_id"
  >,
): ApprovalDescription {
  const actor = approval.runtime_id ?? "AiDEX";
  const args = asObject(approval.arguments) ?? {};
  const preview = asObject(approval.preview);
  // An outside runtime's tools have their own argument shapes: never guess what they mean.
  const native = approval.runtime_id
    ? null
    : planNative(approval.tool_name, args, preview, approval.arguments_truncated, approval.preview_truncated);
  const mcp = !approval.runtime_id && preview?.tool === "mcp.call" ? preview : null;
  const plan: Plan = native ?? {
    action: mcp
      ? `use ${String(mcp.server_tool)} from ${String(mcp.server_name ?? mcp.server)}`
      : `use the tool ${approval.tool_name}`,
  };
  const trimmed = approval.preview_truncated;
  const { diffs, omitted, complete } = plan.needsDiff
    ? readDiffs(approval.preview, trimmed)
    : { diffs: [], omitted: 0, complete: false };
  const rawOpen = approval.arguments_truncated || trimmed || (plan.needsDiff ? !complete : !plan.complete);
  const totals = diffs.reduce(
    (sum, diff) => ({ additions: sum.additions + diff.additions, deletions: sum.deletions + diff.deletions }),
    { additions: 0, deletions: 0 },
  );
  // A trimmed preview has lost files or counts, so no number of files or lines is true for it.
  const counted = !trimmed && diffs.length > 1;
  const lines = diffs.some((diff) => diff.patch) ? `, ${lineStats(totals.additions, totals.deletions)}` : "";
  const notes = [
    ...(plan.needsDiff && trimmed && diffs.length ? ["Some of this change may not be shown here."] : []),
    ...(!trimmed && omitted ? [`${count(omitted, "more file")} not shown here.`] : []),
    ...(counted ? [`${count(diffs.length + omitted, "file")}${lines}`] : []),
    ...(plan.needsDiff && !diffs.length ? ["No diff is available. Check the raw request before you decide."] : []),
  ];
  return {
    question: `Allow ${actor} to ${plan.action}?`,
    action: plan.action,
    sections: plan.sections ?? [],
    diffs,
    notes,
    warnings: plan.warnings ?? [],
    raw: JSON.stringify(
      // The preview is left out only when the diffs above show all of it.
      { tool: approval.tool_name, arguments: approval.arguments, ...(complete ? {} : { preview: approval.preview }) },
      null,
      2,
    ),
    rawOpen,
  };
}
