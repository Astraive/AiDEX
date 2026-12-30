// Which row a tool call gets, and how it went. Pure functions, so they run during prerendering.
import { toolDetails, type AidexPart } from "@aidex/client/chat";
import { MCP_TOOL_PREFIX, NATIVE_TOOL_NAMES } from "@aidex/client/dto/sessions";
import { isCodingTool, textFailure, type PendingState } from "../../../lib/toolDescriptions";

export type ToolPart = Extract<AidexPart, { type: "dynamic-tool" }>;

/**
 * How far the run of a call is. `queued`: it waits for an answer to an earlier call first. A page of saved
 * messages does not say: `unknown`.
 */
export type RunPhase = "active" | "queued" | "over" | "unknown";

export type ToolKind =
  | "web_search"
  | "web_fetch"
  | "skill_load"
  | "artifact_create"
  | "artifact_update"
  | "plan_propose"
  | "mcp"
  | "coding"
  /** A tool of another program, or one AiDEX does not know. */
  | "other";

const nativeKinds: Record<string, ToolKind> = {
  [NATIVE_TOOL_NAMES.webSearch]: "web_search",
  [NATIVE_TOOL_NAMES.webFetch]: "web_fetch",
  [NATIVE_TOOL_NAMES.skillLoad]: "skill_load",
  [NATIVE_TOOL_NAMES.artifactCreate]: "artifact_create",
  [NATIVE_TOOL_NAMES.artifactUpdate]: "artifact_update",
  [NATIVE_TOOL_NAMES.planPropose]: "plan_propose",
};

export function toolKindOf(name: string): ToolKind {
  if (Object.hasOwn(nativeKinds, name)) return nativeKinds[name];
  if (isCodingTool(name)) return "coding";
  return parseMcpToolName(name) ? "mcp" : "other";
}

/** `mcp__<server>__<tool>` split into its server and tool parts. */
export function parseMcpToolName(name: string): { server: string; tool: string } | null {
  if (!name.startsWith(MCP_TOOL_PREFIX)) return null;
  const rest = name.slice(MCP_TOOL_PREFIX.length);
  const split = rest.indexOf("__");
  if (split <= 0 || split + 2 >= rest.length) return null;
  return { server: rest.slice(0, split), tool: rest.slice(split + 2) };
}

/** The arguments of a call as JSON text; as they are while they are cut off. */
export function argumentsOf({ input }: ToolPart): string {
  if (typeof input === "string") return input;
  return input === null || input === undefined ? "" : JSON.stringify(input);
}

const DENIED = "Tool execution denied by user.";

/** What the call came to, as it is saved; undefined while it has no result. */
export function resultOf(part: ToolPart): string | undefined {
  if (part.state === "output-denied") return DENIED;
  if (part.state === "output-error") return part.errorText;
  return part.state === "output-available" && !part.preliminary ? String(part.output) : undefined;
}

/** What a call that still runs has written so far. */
export function liveOutputOf(part: ToolPart): string | undefined {
  return part.state === "output-available" && part.preliminary ? String(part.output) : undefined;
}

export const pendingOf = (phase: RunPhase): PendingState =>
  ({ active: "running", queued: "queued", over: "missing", unknown: "unknown" } as const)[phase];

export type ToolOutcome = { status: "running" | "pending" | "completed" | "failed"; statusText?: string };

/** How a call went, from its result or, without one, from its run. */
export function toolOutcome(part: ToolPart, phase: RunPhase): ToolOutcome {
  const result = resultOf(part);
  if (result !== undefined) {
    const words = textFailure(result) ?? (part.state === "output-error" ? "Failed" : null);
    return words ? { status: "failed", statusText: words } : { status: "completed" };
  }
  if (phase === "active") return { status: "running" };
  if (phase === "queued") return { status: "pending" };
  return phase === "over" ? { status: "failed", statusText: "No result" } : { status: "completed" };
}

/** Aggregate status of a group: running while any member runs, failed when one failed. */
export function groupOutcome(parts: readonly ToolPart[], phase: RunPhase): ToolOutcome {
  const outcomes = parts.map((part) => toolOutcome(part, phase));
  const open = (["running", "pending"] as const).find((state) => outcomes.some(({ status }) => status === state));
  if (open) return { status: open };
  if (outcomes.some(({ status }) => status === "failed")) return { status: "failed", statusText: "Some failed" };
  return { status: "completed" };
}

/** How long a call took, if its run was followed. */
export const durationOf = (part: ToolPart): number | undefined => toolDetails(part).progress?.duration_ms;
