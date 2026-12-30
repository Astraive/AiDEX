import { useRef } from "react";
import type { ChatSession } from "@aidex/client/chat";
import type { SessionConfig } from "@aidex/client/dto/sessions";
import { toAidexError } from "@aidex/client/errors";
import { call } from "@aidex/client/rpc";
import { useNavigation } from "../../../app/providers/navigation";
import { usePreferences } from "../../../app/providers/preferences";
import { useToast } from "../../../app/providers/toast";
import { modelTargetOf, parseModelKey } from "../../model-manager/catalog/modelKeys";
import { useChats } from "../chats/ChatsProvider";
import { forkTitle, type AgentContinuation } from "../continuation/agentContinuation";
import { deliver } from "./deliver";
import type { ThreadChanges } from "./useThreadChanges";
import type { ThreadSetup } from "./useThreadSetup";

type Options = {
  setup: ThreadSetup;
  changes: ThreadChanges;
  session: ChatSession | undefined;
  /** An instruction that was not sent goes into the composer. */
  onNotSent: (instruction: string) => void;
};

/** "Continue as Agent". Both ways throw when the thread could not change, for the dialog to say why. */
export function useContinueAsAgent({ setup, changes, session, onNotSent }: Options) {
  const chats = useChats();
  const { navigate } = useNavigation();
  const preferences = usePreferences();
  const notify = useToast();
  /** A copy that is asked for again with the same content is made once. */
  const command = useRef({ request: "", id: "" });

  const configurationOf = ({ modelKey, workspaceId, permission }: AgentContinuation): SessionConfig => {
    const model = parseModelKey(modelKey);
    if (model?.kind !== "native") throw new Error("Choose a model that can use agent tools.");
    return setup.configuration({ mode: "agent", workspaceId, permission, target: modelTargetOf(model) });
  };

  /** Changes this thread, then sends the first instruction. False: the instruction was not sent. */
  const continueHere = async (choice: AgentContinuation): Promise<boolean> => {
    if (!session) throw new Error("The thread is still loading.");
    await changes.save(configurationOf(choice));
    const instruction = choice.instruction.trim();
    if (!instruction) return true;
    try {
      await deliver(session, instruction);
      return true;
    } catch (caught) {
      onNotSent(instruction);
      const { message } = toAidexError(caught);
      notify(`Switched to Agent, but the first instruction was not sent (${message}). It is in the composer.`, "danger");
      return false;
    }
  };

  /** Copies this thread into a new one, opens that, and sends the first instruction there. */
  const continueInNewChat = async (choice: AgentContinuation): Promise<void> => {
    const { threadId, conversation } = setup;
    if (!threadId || !conversation) throw new Error("The thread is still loading.");
    const configuration = configurationOf(choice);
    const title = forkTitle(conversation.title);
    const request = JSON.stringify([threadId, configuration, title]);
    if (command.current.request !== request) command.current = { request, id: crypto.randomUUID() };
    const fork = await call("conversation.fork", {
      source_id: threadId,
      configuration,
      title,
      command_id: command.current.id,
    });
    command.current = { request: "", id: "" };
    const instruction = choice.instruction.trim();
    if (instruction)
      try {
        await deliver(chats.open(fork.id), instruction);
      } catch (caught) {
        // The new thread is there; its composer gets the instruction to send again.
        preferences.setPendingPrompt(instruction);
        notify(`The new thread is open, but its first instruction was not sent: ${toAidexError(caught).message}`, "danger");
      }
    navigate({ page: "agent", id: fork.id });
  };

  return { continueHere, continueInNewChat };
}
