// What an approval asks for, in plain words, with the change it would make. Built only from the
// daemon's request (tool name, arguments, preview); anything it cannot show this way is marked so the
// card opens the raw request.
import type { Approval } from "@aidex/client/dto/sessions";
import { countedLines, visibleHost, visibleName, visiblePatch, visibleText } from "@aidex/ui/visible-text";
import { localPlace, readAddress } from "./approvalAddress";
import { letterWarnings } from "./approvalLetters";
import { commandLine, count, lineStats } from "./toolDescriptions";

export type ApprovalDiff = {
  path: string;
  /** Unified diff of the file, with unseen characters as codes; null when there is no text to show. */
  patch: string | null;
  additions: number;
  deletions: number;
  /** The patch stops early, so line counts read from it would be wrong. */
  cut: boolean;
  /** Why the diff is missing or partial. */
  note?: string;
};

/** `prose`: written for people, so a wide space in it is only a space. */
export type RequestSection = { title: string; text: string; prose?: boolean };

export type ApprovalDescription = {
  /** "edit auth.ts", for the title of the request and for confirmations. */
  action: string;
  /** Who asks: AiDEX, or the runtime whose tool it is. */
  requester: string;
  /** What the request can do, whatever it is about: "It runs on this computer and can change files." */
  effect: string;
  /** Input the decision depends on: the command, its input, a commit message, where a push goes, the files of a deleted folder. */
  sections: RequestSection[];
  diffs: ApprovalDiff[];
  /** How much changes: "3 files, +10 −2". */
  changes?: string;
  notes: string[];
  /** What makes the request riskier than it reads; shown beside the decision, however long the request is. */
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

/** A command longer than this says in its title how many lines it has. */
const LONG_COMMAND = 20;

const baseName = (path: string): string => visibleName(path.split(/[\\/]/).filter(Boolean).at(-1) ?? path);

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

/** A file in a deleted folder: the daemon lists it without its contents or line counts. */
const DELETED = "This file will be deleted. Its contents are not shown.";

/** Why a file has no patch, and whether that leaves the change fully described. */
function withoutPatch(file: Fields): { note: string; complete: boolean } {
  if (file.kind === "deleted") {
    if (file.binary === true) return { note: "This binary file will be deleted.", complete: false };
    if (file.truncated === true)
      return { note: "This file will be deleted. It is too large to show.", complete: false };
    return { note: DELETED, complete: true };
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
    const sentPatch = asString(file.unified);
    const patch = sentPatch && visiblePatch(sentPatch);
    const additions = asNumber(file.additions);
    const deletions = asNumber(file.deletions);
    const cut =
      sentPatch !== null &&
      (file.truncated === true ||
        (trimmed && new TextEncoder().encode(sentPatch).length >= CUT_STRING_BYTES) ||
        !patchMatches(sentPatch, additions, deletions));
    const missing = patch ? null : withoutPatch(file);
    const unseen = patch !== sentPatch;
    const note = cut
      ? "This diff is cut short."
      : unseen
        ? "This file has characters that cannot be seen. They are written as codes, such as [U+200B]."
        : (missing?.note ?? (file.binary === true ? "Binary file, so there is no text to compare." : undefined));
    if (cut || unseen || file.binary === true || missing?.complete === false) complete = false;
    return [{ path: visibleName(path), patch, additions, deletions, cut, note }];
  });
  const omitted = asNumber(value?.files_omitted);
  return { diffs, omitted, complete: complete && omitted === 0 };
}

type Plan = {
  action: string;
  effect: string;
  sections?: RequestSection[];
  notes?: string[];
  warnings?: string[];
  needsDiff?: boolean;
  complete?: boolean;
};

/**
 * A push, with where it goes (`PushDestination` in `crates/tools/src/git/remote.rs`). The call names only a
 * remote and the repository decides where that leads, so the server is part of the question.
 */
function planPush(args: Fields, preview: Fields | null, trimmed: boolean): Plan | null {
  const branch = asString(args.branch);
  if (!branch) return null;
  const remote = asString(args.remote) ?? "origin";
  const push = `push ${visibleName(branch)} to ${visibleName(remote)}`;
  const effect = "It sends commits from this project to another place.";
  const upstream = args.set_upstream === true ? [`${remote} also becomes the place this branch pulls from.`] : [];

  const destination = asObject(preview?.destination);
  const resolved = asObject(destination?.resolved);
  const display = asString(resolved?.display);
  const local = resolved?.transport === "local";
  const name = asString(resolved?.host);
  if (!display || (!name && !local))
    return {
      action: push,
      effect,
      notes: upstream,
      warnings: [
        destination?.external === true
          ? "AiDEX cannot tell where this push goes, so it will not run. Set the remote's address in the repository's config file, or push yourself."
          : "AiDEX cannot tell where this push goes.",
      ],
      complete: false,
    };

  const port = asNumber(resolved?.port);
  const host = name && port && name.includes(":") ? `[${name}]` : name;
  const address = readAddress(display, name, trimmed);
  const login = resolved?.embeds_credentials === true ? ["The address holds a login, which is not shown here."] : [];
  const warnings = [...address.warnings];
  if (destination?.external !== false)
    warnings.push("Git settings outside this repository's config file may also apply. The push stops if they lead to another address.");
  else if (resolved?.exact !== true)
    warnings.push("This repository's Git settings can send the push to a different address, or to more than one. AiDEX does not stop that.");
  return {
    action: `${push} (${host ? `${visibleHost(host)}${port ? `:${port}` : ""}` : localPlace(display)})`,
    effect,
    sections: [address.section],
    notes: [...login, ...upstream],
    warnings,
    complete: warnings.length === 0,
  };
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
      return {
        action: `${exists === "created" ? "create" : "change"} ${baseName(path)}`,
        effect: exists === "created" ? "It adds a file to the project." : "It changes a file of the project.",
        warnings: letterWarnings(path),
        needsDiff: true,
      };
    case "fs_patch":
      return path
        ? {
            action: `edit ${baseName(path)}`,
            effect: "It changes a file of the project.",
            warnings: letterWarnings(path),
            needsDiff: true,
          }
        : null;
    case "fs_delete":
      if (!path) return null;
      return {
        action: args.recursive === true ? `delete ${visibleName(path)} and everything in it` : `delete ${baseName(path)}`,
        effect: args.recursive === true ? "It deletes files from the project." : "It deletes a file from the project.",
        warnings: letterWarnings(path),
        needsDiff: true,
      };
    case "shell_exec": {
      const line = commandLine(args);
      if (!line) return null;
      const folder = asString(args.cwd);
      const stdin = asString(args.stdin);
      const lines = countedLines(line).split("\n").length;
      return {
        action: "run a command",
        effect: "It runs on this computer and can change files.",
        complete: true,
        warnings: letterWarnings([line, folder].join("\n")),
        sections: [
          { title: title(lines > LONG_COMMAND ? `Command, ${lines} lines` : "Command"), text: visibleName(line) },
          ...(folder ? [{ title: title("Folder"), text: visibleName(folder) }] : []),
          ...(stdin ? [{ title: title("Input sent to the command"), text: visibleName(stdin) }] : []),
        ],
      };
    }
    case "git_commit": {
      const message = asString(args.message);
      const paths = Array.isArray(args.paths) ? args.paths.filter((item) => typeof item === "string") : [];
      if (!message || !paths.length) return null;
      return {
        action: argsCut ? "commit files" : `commit ${count(paths.length, "file")}`,
        effect: "It saves the changes of these files in the project's history.",
        warnings: letterWarnings(paths.join("\n")),
        complete: true,
        sections: [
          { title: title("Message"), text: message, prose: true },
          { title: title("Files"), text: paths.map(visibleName).join("\n") },
        ],
      };
    }
    case "git_push":
      return planPush(args, preview, previewCut);
    case "web_fetch": {
      const url = asString(args.url);
      if (!url) return null;
      const host = asString(preview?.host);
      const address = readAddress(url, host, argsCut);
      return {
        action: host ? `open a web page on ${visibleHost(host)}` : "open a web page",
        effect: "It reads a page from the internet.",
        sections: [address.section],
        warnings: address.warnings,
        complete: host !== null && !address.warnings.length,
      };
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
  const args = asObject(approval.arguments) ?? {};
  const preview = asObject(approval.preview);
  // An outside runtime's tools have their own argument shapes: never guess what they mean.
  const native = approval.runtime_id
    ? null
    : planNative(approval.tool_name, args, preview, approval.arguments_truncated, approval.preview_truncated);
  const mcp = !approval.runtime_id && preview?.tool === "mcp.call" ? preview : null;
  // An outside runtime says in its own words what it asks for.
  const words = approval.runtime_id ? asString(args.request) : null;
  const plan: Plan = native ?? {
    action: mcp
      ? `use ${String(mcp.server_tool)} from ${String(mcp.server_name ?? mcp.server)}`
      : `use the tool ${approval.tool_name}`,
    effect: mcp
      ? "It runs a tool of an MCP server, which can also act outside this project."
      : "It runs on this computer and can change files.",
    sections: words ? [{ title: approval.arguments_truncated ? "Request (cut short)" : "Request", text: words }] : [],
    warnings: words ? letterWarnings(words) : [],
  };
  const trimmed = approval.preview_truncated;
  const { diffs, omitted, complete } = plan.needsDiff
    ? readDiffs(approval.preview, trimmed)
    : { diffs: [], omitted: 0, complete: false };
  const totals = diffs.reduce(
    (sum, diff) => ({ additions: sum.additions + diff.additions, deletions: sum.deletions + diff.deletions }),
    { additions: 0, deletions: 0 },
  );
  // A trimmed preview has lost files or counts, so no number of files or lines is true for it.
  const counted = !trimmed && diffs.length > 1;
  const lines = diffs.some((diff) => diff.patch) ? `, ${lineStats(totals.additions, totals.deletions)}` : "";
  // The files of a deleted folder are one list, not the same note under each of them.
  const deleted = diffs.filter((diff) => diff.note === DELETED);
  const listed = deleted.length > 1;
  // The tool names only the first files of a large folder; the others are nowhere in the request.
  const unlisted = !trimmed && omitted > 0;
  const total = diffs.length + omitted;
  // The raw request names the same files once more, so it adds nothing.
  const repeated = unlisted && listed && deleted.length === diffs.length;
  const rawOpen =
    approval.arguments_truncated || trimmed || (plan.needsDiff ? !complete && !repeated : !plan.complete);
  // The tool counted every line of a large change, but sent only the first of them.
  const cut = trimmed ? [] : diffs.filter((diff) => diff.cut);
  const list = {
    title: trimmed
      ? "Files to delete (cut short)"
      : unlisted
        ? `Files to delete (first ${deleted.length} of ${total})`
        : "Files to delete",
    text: deleted.map((diff) => diff.path).join("\n"),
  };
  const notes = [
    ...(plan.notes ?? []),
    ...(listed ? ["The contents of these files are not shown."] : []),
    ...(plan.needsDiff && trimmed && diffs.length ? ["Some of this change may not be shown here."] : []),
    ...(plan.needsDiff && !diffs.length ? ["No diff is available. Check the raw request before you decide."] : []),
  ];
  const warnings = [
    ...(plan.warnings ?? []),
    ...(unlisted
      ? [
          `Only ${diffs.length} of ${count(total, "file")} are listed above. This request ${approval.tool_name === "fs_delete" ? "deletes" : "changes"} all ${total}.`,
        ]
      : []),
    ...cut.map(
      (diff) =>
        `The diff of ${baseName(diff.path)} is cut short: it changes ${lineStats(diff.additions, diff.deletions)} lines in all.`,
    ),
  ];
  const action = visibleText(plan.action);
  return {
    action,
    requester: visibleText(approval.runtime_id ?? "AiDEX"),
    effect: plan.effect,
    sections: [...(plan.sections ?? []), ...(listed ? [list] : [])].map((section) => ({
      ...section,
      text: countedLines(visibleText(section.text)),
    })),
    diffs: listed ? diffs.filter((diff) => !deleted.includes(diff)) : diffs,
    changes: counted ? `${count(total, "file")}${lines}` : undefined,
    notes: notes.map(visibleText),
    warnings,
    raw: visibleText(
      JSON.stringify(
        // The preview is left out only when the diffs above show all of it.
        { tool: approval.tool_name, arguments: approval.arguments, ...(complete ? {} : { preview: approval.preview }) },
        null,
        2,
      ),
    ),
    rawOpen,
  };
}
