// One tool call as a message part, from what is saved of it and what its run says while it works.
import type { DynamicToolUIPart } from "ai";
import type { Approval, Message, ToolCall } from "../dto/sessions";
import { UNKNOWN_TOOL, type CallState, type ToolDetails } from "./messages";

/** A call in a saved answer, with its result and the request made for it. */
export type SavedCall = {
  /** No other call of the answer has it. */
  id: string;
  /** The id it is saved with, which `stored_call_id` of events names. */
  stored: string | null;
  /** The message that made the call, and the call's place in it. */
  index: number;
  position: number;
  call?: ToolCall;
  result?: Message;
  approval?: Approval;
};

/** What the events of a run said about one call. */
export type FollowedCall = {
  /** The id the call is saved with, when the events name it. */
  stored?: string;
  state: CallState;
  duration_ms?: number;
  tool_id?: string;
  /** Why it failed, without the private part. */
  message?: string;
  arguments?: LiveDetail;
  output?: LiveDetail;
  result?: LiveDetail;
};
/** The whole text each time, unless the sender left some of it out. */
type LiveDetail = { text: string; truncated: boolean };

export const hasEnded = (state: CallState): boolean => state !== "requested" && state !== "running";
/** The live text that stands for the output: what the call came to, once it ended. */
const liveOutput = ({ state, output, result }: FollowedCall): LiveDetail | undefined =>
  hasEnded(state) ? (result ?? output) : output;

const DENIED = "Tool execution denied by user.";
/** The results of calls that a run was still to handle, or to finish, when it was stopped. */
const GIVEN_UP = [
  "Tool execution did not complete successfully.",
  "Tool interrupted or approval expired",
];
/** Results the harness writes in place of a tool's output (crates/harness/src/execution.rs). */
const FAILURES = [
  "Tool refused:",
  "Tool failed:",
  "The MCP tool reported an error:",
  ...GIVEN_UP,
];
const startsWithOne = (text: string, starts: readonly string[]): boolean =>
  starts.some((start) => text.startsWith(start));

function parseJson(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
}

/** The arguments as an object; as text while they are cut off or not valid. */
const inputOf = (text: string): unknown => parseJson(text) ?? text;

/** Whether a person refused the call. */
export const isDenied = ({ content }: Message): boolean => content.trimStart().startsWith(DENIED);

function outcomeOf(result: Message): "output-available" | "output-error" | "output-denied" {
  const text = result.content.trimStart();
  if (isDenied(result)) return "output-denied";
  if (startsWithOne(text, FAILURES)) return "output-error";
  return errorOf(text)?.is_error === true ? "output-error" : "output-available";
}

const errorOf = (result: string): { is_error?: unknown; effect?: unknown } | undefined =>
  result.startsWith("{") ? (parseJson(result) as object | undefined) : undefined;

/** Whether a call was sent back to the model as it was: no event and no request was about it. */
export const isUnstarted = (result: Message | undefined): boolean =>
  result !== undefined && errorOf(result.content)?.effect === "not_started";

/** Whether no event told what a call with this result came to. */
export const isLeftOut = (result: Message | undefined): boolean =>
  result !== undefined && (isUnstarted(result) || startsWithOne(result.content, GIVEN_UP));

/** Whether what events said about a call goes with what is saved of this one. */
export function canBeAbout({ state }: FollowedCall, { result, approval }: SavedCall): boolean {
  if (!result) return !hasEnded(state) || approval?.status !== "pending";
  if (isUnstarted(result)) return false;
  return hasEnded(state) !== startsWithOne(result.content, GIVEN_UP);
}

const answers: Record<Approval["status"], { approved: boolean; reason?: string } | undefined> = {
  pending: undefined,
  approved: { approved: true },
  denied: { approved: false },
  expired: { approved: false, reason: "expired" },
};
/** The request as a part shows it, with the saved record and the answer it got. */
const requestOf = (approval: Approval) => ({
  id: approval.id,
  descriptor: approval,
  ...answers[approval.status],
});

/** A part's state with the fields only that state has. */
type State = { state: DynamicToolUIPart["state"]; output?: unknown; errorText?: string; preliminary?: true };

function ended(outcome: ReturnType<typeof outcomeOf>, text: string): State {
  if (outcome === "output-available") return { state: outcome, output: text };
  return outcome === "output-error" ? { state: outcome, errorText: text } : { state: outcome };
}

function stateOf(
  { result, approval }: Pick<SavedCall, "result" | "approval">,
  followed: FollowedCall | undefined,
  saved: boolean,
): State {
  if (result) return ended(outcomeOf(result), result.content);
  // Nothing a call said hides that its run waits for an answer.
  if (approval?.status === "pending") return { state: "approval-requested" };
  // A saved call has ended once its result is saved. The calls of another program never are.
  if (!saved && followed?.state === "completed")
    return ended("output-available", liveOutput(followed)?.text ?? "");
  if (!saved && followed?.state === "failed")
    return ended("output-error", followed.result?.text ?? followed.message ?? "");
  if (!saved && followed?.state === "denied") return ended("output-denied", "");
  if (followed?.output !== undefined)
    return { ...ended("output-available", followed.output.text), preliminary: true };
  return { state: approval ? "approval-responded" : "input-available" };
}

function partOf(
  id: string,
  toolName: string,
  input: unknown,
  { state, ...fields }: State,
  details: ToolDetails,
  approval?: Approval,
): DynamicToolUIPart {
  return {
    type: "dynamic-tool",
    toolCallId: id,
    toolName,
    // The daemon runs the tool: nothing here has to.
    providerExecuted: true,
    toolMetadata: details,
    input,
    state,
    ...fields,
    ...(approval ? { approval: requestOf(approval) } : {}),
  } as DynamicToolUIPart;
}

/** `output`: the live text the part shows as its output. */
function detailsOf(followed: FollowedCall | undefined, output?: LiveDetail): ToolDetails {
  if (!followed) return {};
  const { state, duration_ms } = followed;
  return {
    progress: { state, ...(duration_ms === undefined ? {} : { duration_ms }) },
    ...(output?.truncated ? { output_truncated: true } : {}),
  };
}

/** The part of a call the conversation holds. */
export function savedCallPart(saved: SavedCall, followed?: FollowedCall): DynamicToolUIPart {
  const { id, stored, index, position, call, result, approval } = saved;
  const start = call?.arguments ?? "";
  const said = followed?.arguments?.text ?? "";
  const isCut = !call || call.arguments_truncated;
  const text = isCut && said.startsWith(start) ? said : start;
  const details = detailsOf(followed, result ? undefined : followed?.output);
  if (stored !== null) details.call_id = stored;
  if (call)
    details.arguments = {
      index,
      position,
      bytes: call.arguments_bytes,
      truncated: call.arguments_truncated,
    };
  if (result)
    details.result = {
      index: result.original_index,
      bytes: result.content_bytes,
      truncated: result.content_truncated,
    };
  const state = stateOf(saved, followed, true);
  // The view shows four calls of a message. What one past them does, only its request says.
  if (!call && approval) return partOf(id, approval.tool_name, approval.arguments, state, details, approval);
  return partOf(id, call?.name ?? UNKNOWN_TOOL, inputOf(text), state, details, approval);
}

/** A tool id the harness made from a name it did not pass on (crates/harness/src/runtimes.rs). */
const HASHED = /^tool_[0-9a-f]{16,}$/;
/** The tool of a call another program ran, if its events name it. */
export const toolOf = ({ tool_id }: FollowedCall): string | undefined =>
  tool_id && !HASHED.test(tool_id) ? tool_id : undefined;

/**
 * The part of a call another program ran: the conversation holds only the request made for it. A
 * part with a request shows what the request asks for, because that is what a person approves.
 */
export function followedCallPart(
  id: string,
  followed: FollowedCall,
  approval?: Approval,
): DynamicToolUIPart {
  const input = followed.arguments;
  return partOf(
    id,
    approval?.tool_name ?? toolOf(followed) ?? UNKNOWN_TOOL,
    approval ? approval.arguments : input ? inputOf(input.text) : null,
    stateOf({ approval }, followed, false),
    detailsOf(followed, liveOutput(followed)),
    approval,
  );
}

/** A request that belongs to no call shown, as a call of its own. */
export function approvalPart(approval: Approval): DynamicToolUIPart {
  const { id, tool_name, arguments: input, status } = approval;
  const state = status === "pending" ? "approval-requested" : "approval-responded";
  return partOf(`approval:${id}`, tool_name, input, { state }, {}, approval);
}
