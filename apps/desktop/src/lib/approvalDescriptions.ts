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
  /** Why the diff is missing or partial. */
  note?: string;
};

export type ApprovalDescription = {
  /** "Allow AiDEX to edit auth.ts?" */
  question: string;
  /** "edit auth.ts", for button names and confirmations. */
  action: string;
  /** Input the decision depends on: the command, its input, a commit message. */
  sections: ToolSection[];
  diffs: ApprovalDiff[];
  notes: string[];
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

function readDiffs(preview: unknown): { diffs: ApprovalDiff[]; omitted: number; complete: boolean } {
  const value = asObject(preview);
  const files = Array.isArray(value?.files) ? value.files : [];
  let complete = files.length > 0;
  const diffs = files.flatMap((item): ApprovalDiff[] => {
    const file = asObject(item);
    const path = asString(file?.path);
    if (!file || !path) {
      complete = false;
      return [];
    }
    const patch = asString(file.unified);
    const additions = asNumber(file.additions);
    const deletions = asNumber(file.deletions);
    const note =
      file.binary === true
        ? "Binary file, so there is no text to compare."
        : file.truncated === true
          ? "This diff is cut short."
          : !patch && additions + deletions === 0
            ? "No lines change."
            : !patch
              ? "No diff was sent for this file."
              : undefined;
    if (note && note !== "No lines change.") complete = false;
    return [{ path, patch, additions, deletions, note }];
  });
  const omitted = asNumber(value?.files_omitted);
  return { diffs, omitted, complete: complete && omitted === 0 };
}

type Plan = { action: string; sections?: ToolSection[]; needsDiff?: boolean; complete?: boolean };

/** The plain action for a built-in tool's arguments; null when they are not what the tool expects. */
function planNative(tool: string, args: Fields, preview: Fields | null): Plan | null {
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
          { title: folder ? `Command, run in ${folder}` : "Command", text: line },
          ...(stdin ? [{ title: "Input sent to the command", text: stdin }] : []),
        ],
      };
    }
    case "git_commit": {
      const message = asString(args.message);
      const paths = Array.isArray(args.paths) ? args.paths.filter((item) => typeof item === "string") : [];
      if (!message || !paths.length) return null;
      return {
        action: `commit ${count(paths.length, "file")}`,
        complete: true,
        sections: [
          { title: "Message", text: message },
          { title: "Files", text: paths.join("\n") },
        ],
      };
    }
    case "git_push": {
      const branch = asString(args.branch);
      if (!branch) return null;
      return { action: `push ${branch} to ${asString(args.remote) ?? "origin"}`, complete: true };
    }
    case "web_fetch": {
      const url = asString(args.url);
      return url ? { action: "open a web page", complete: true, sections: [{ title: "Address", text: url }] } : null;
    }
    default:
      return null;
  }
}

export function describeApproval(
  approval: Pick<Approval, "tool_name" | "arguments" | "preview" | "runtime_id">,
): ApprovalDescription {
  const actor = approval.runtime_id ?? "AiDEX";
  const args = asObject(approval.arguments) ?? {};
  const preview = asObject(approval.preview);
  // An outside runtime's tools have their own argument shapes: never guess what they mean.
  const native = approval.runtime_id ? null : planNative(approval.tool_name, args, preview);
  const mcp = !approval.runtime_id && preview?.tool === "mcp.call" ? preview : null;
  const plan: Plan = native ?? {
    action: mcp
      ? `use ${String(mcp.server_tool)} from ${String(mcp.server_name ?? mcp.server)}`
      : `use the tool ${approval.tool_name}`,
  };
  const { diffs, omitted, complete } = plan.needsDiff
    ? readDiffs(approval.preview)
    : { diffs: [], omitted: 0, complete: false };
  const rawOpen = plan.needsDiff ? !complete : !plan.complete;
  const totals = diffs.reduce(
    (sum, diff) => ({ additions: sum.additions + diff.additions, deletions: sum.deletions + diff.deletions }),
    { additions: 0, deletions: 0 },
  );
  const notes = [
    ...(omitted ? [`${count(omitted, "more file")} not shown here.`] : []),
    ...(diffs.length > 1 ? [`${count(diffs.length + omitted, "file")}, ${lineStats(totals.additions, totals.deletions)}`] : []),
    ...(plan.needsDiff && !diffs.length ? ["No diff is available. Check the raw request before you decide."] : []),
  ];
  return {
    question: `Allow ${actor} to ${plan.action}?`,
    action: plan.action,
    sections: plan.sections ?? [],
    diffs,
    notes,
    raw: JSON.stringify(
      { tool: approval.tool_name, arguments: approval.arguments, ...(diffs.length ? {} : { preview: approval.preview }) },
      null,
      2,
    ),
    rawOpen,
  };
}
