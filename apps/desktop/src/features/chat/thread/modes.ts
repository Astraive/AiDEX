// The modes a thread can change to, and why one is not there.
import type { ConversationMode } from "@aidex/client/dto/sessions";
import type { ThreadSetup } from "./useThreadSetup";

export const MODE_LABELS: Record<ConversationMode, string> = { chat: "Chat", plan: "Plan", agent: "Agent" };
const MODE_FACTS: Record<ConversationMode, string> = {
  chat: "no agent tools",
  plan: "project context",
  agent: "coding tools",
};

type Setup = Pick<ThreadSetup, "resolved" | "isExternal" | "conversation" | "mode">;

/** Its model has no tools of its own to work with. */
export const cannotUseTools = ({ resolved, isExternal }: Pick<Setup, "resolved" | "isExternal">): boolean =>
  !isExternal && resolved.model?.capabilities.tool_calls !== "native";

/** A thread with history becomes an agent through a dialog, which asks for a project, permissions and a model. */
export const canContinueAsAgent = ({ conversation, isExternal }: Pick<Setup, "conversation" | "isExternal">): boolean =>
  !!conversation && conversation.total_messages > 0 && conversation.mode !== "agent" && !isExternal;

export function modeOptions(setup: Setup): { value: ConversationMode; label: string; disabled: boolean }[] {
  const isDisabled: Record<ConversationMode, boolean> = {
    // Agent runtimes run only as agents.
    chat: setup.isExternal,
    plan: setup.isExternal,
    // The dialog offers a model that can.
    agent: cannotUseTools(setup) && !canContinueAsAgent(setup),
  };
  return (["chat", "plan", "agent"] as const).map((value) => ({
    value,
    label: `${MODE_LABELS[value]} · ${MODE_FACTS[value]}`,
    disabled: isDisabled[value],
  }));
}
