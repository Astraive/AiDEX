// What a project would have an agent runtime run, in words for the person who decides about it.
import type { WorkspaceTrust, WorkspaceTrustItem, WorkspaceTrustKind } from "@aidex/client/dto/runtime";
import type { Program } from "@aidex/ui/chat";
import { letterWarnings } from "../../../lib/approvalLetters";

const KINDS: Record<WorkspaceTrustKind, string> = {
  extension: "Extension",
  hook: "Hook",
  tool: "Tool",
  command: "Command",
  server: "MCP server",
  settings: "Settings",
  file: "File",
};

/** Whether a person has to look at the list: something would run, and nobody decided about it as it is now. */
export const needsDecision = ({ state, items }: Pick<WorkspaceTrust, "state" | "items">): boolean =>
  items.length > 0 && state !== "trusted" && state !== "untrusted";

export const programOf = ({ kind, path, name, command, files }: WorkspaceTrustItem): Program => ({
  kind: KINDS[kind] ?? "File",
  path,
  name,
  command,
  note: files === undefined ? undefined : files === 1 ? "1 file" : `${files} files`,
});

/** Letters in the list that can make a file or command look like another one. */
export const trustWarnings = (items: readonly WorkspaceTrustItem[]): string[] =>
  letterWarnings(items.flatMap(({ path, name, command }) => [path, name ?? "", command ?? ""]).join("\n"));
