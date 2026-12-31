import { useEffect, useRef, useState } from "react";
import type { ChatSession, SentWith } from "@aidex/client/chat";
import type { AttachmentRef } from "@aidex/client/dto/attachments";
import type { ConversationMode, SessionConfig } from "@aidex/client/dto/sessions";
import type { SkillId, SkillSummary } from "@aidex/client/dto/skills";
import { call } from "@aidex/client/rpc";
import { useNavigation } from "../../../app/providers/navigation";
import { useToast } from "../../../app/providers/toast";
import { errorText } from "../../../lib/errorText";
import { isExternalRuntime } from "../../model-manager/catalog/modelKeys";
import { attachmentSendBlock } from "../attachments/attachmentFiles";
import type { useConversationAttachments } from "../attachments/useConversationAttachments";
import { useChats } from "../chats/ChatsProvider";
import { invokedSkillIds, invokedSkillsProblem } from "../composer/composerText";
import { configurationChanged } from "../sessionConfig";
import { deliver } from "./deliver";
import type { ThreadChanges } from "./useThreadChanges";
import type { ThreadSetup } from "./useThreadSetup";

/** Why external runtimes cannot take attachments (the attach button's tooltip and drop overlay). */
export const EXTERNAL_ATTACH_REASON = "Attachments work with AiDEX native models";

type Options = {
  session: ChatSession | undefined;
  setup: ThreadSetup;
  /** Why nothing in this thread can be answered now, if that is known (`useThreadReadiness`). */
  notReady: string | undefined;
  changes: ThreadChanges;
  attachments: ReturnType<typeof useConversationAttachments>;
  webSearch: { on: boolean; adopt: (id: string) => void };
  isWebAvailable: boolean;
  skills: readonly SkillSummary[];
  /** Asks what the runtime may run in the project, if that is open. False: the message must wait. */
  confirmTrust: (configuration: SessionConfig) => Promise<boolean>;
};

export type SendOptions = {
  /** The composer sends it: with its attachments and the skills it mentions. */
  picked?: ReadonlyMap<string, SkillId>;
  /** The mode the thread changes to first. */
  mode?: ConversationMode;
  /** What an earlier message was sent with, to send it once more. */
  sent?: SentWith;
};

/**
 * Sends messages of a thread; a new one gets its conversation with the first. `send` says whether the
 * message is in the thread now, where one that did not arrive stays as not sent. Otherwise nothing was
 * sent, and `changes.error` says why.
 */
export function useSendMessage(options: Options) {
  const { session, setup, notReady, changes, attachments, webSearch, isWebAvailable, skills, confirmTrust } = options;
  const { threadId } = setup;
  const chats = useChats();
  const { replace } = useNavigation();
  const notify = useToast();
  const [isSending, setIsSending] = useState(false);
  /** The conversation a new thread got, when its first message was not sent after all. */
  const created = useRef<{ id: string; configuration: SessionConfig }>(undefined);
  /** False once someone went to another screen, which a send that ends then must not take over. */
  const isShown = useRef(true);
  useEffect(() => {
    isShown.current = true;
    return () => {
      isShown.current = false;
    };
  }, []);

  const attachmentBlock = attachmentSendBlock({
    items: attachments.items,
    external: setup.isExternal,
    model: setup.resolved.model && {
      name: setup.current.name,
      input: setup.resolved.model.input,
      vision: setup.resolved.model.capabilities.vision,
    },
  });

  const requireModel = () => {
    if (notReady) throw new Error(notReady);
    const { name } = setup.current;
    const { state } = setup.resolved;
    if (state === "none") throw new Error("Choose a model first.");
    if (state === "loading-local") throw new Error(`${name} is still loading. Send when it is ready.`);
    if (state !== "ready") throw new Error(`${name} is not available right now. Choose another model.`);
  };

  /** The conversation the message goes to, with `configuration`. */
  const conversationFor = async (configuration: SessionConfig): Promise<string> => {
    if (threadId) {
      const saved = setup.conversation;
      if (saved && configurationChanged(saved, configuration)) await changes.save(configuration);
      return threadId;
    }
    const known = created.current;
    if (!known) {
      const { id } = await call("conversation.create", configuration);
      created.current = { id, configuration };
      webSearch.adopt(id);
      attachments.adopt(id);
      return id;
    }
    if (configurationChanged(known.configuration, configuration)) {
      await call("agent.configuration.set", { session_id: known.id, configuration });
      created.current = { id: known.id, configuration };
    }
    return known.id;
  };

  const sentWith = (text: string, { mode, runtime_id }: SessionConfig, { picked, sent }: SendOptions): SentWith => {
    // External runtimes find their own skills and tools; they get the text unchanged.
    if (isExternalRuntime(runtime_id)) return {};
    if (sent) return sent;
    const invoked = picked ? invokedSkillIds(text, skills, picked) : [];
    const problem = invokedSkillsProblem(invoked);
    if (problem) throw new Error(problem);
    return {
      ...(invoked.length ? { skills: invoked } : {}),
      ...(mode === "chat" && webSearch.on && isWebAvailable ? { web_search: true } : {}),
    };
  };

  const send = async (draft: string, options: SendOptions = {}): Promise<boolean> => {
    const text = draft.trim();
    const isAttaching = !!options.picked && attachments.items.length > 0;
    // `attachments.sending`: a send that began before this page was shown again is still on its way.
    if (isSending || changes.isBusy || attachments.sending || (!text && !isAttaching)) return false;
    setIsSending(true);
    changes.setError(undefined);
    try {
      requireModel();
      if (isAttaching && attachmentBlock) throw new Error(attachmentBlock);
      // A message of attachments only is titled by their names.
      const title = (text || attachments.items.map(({ name }) => name).join(", ")).slice(0, 72);
      const configuration = setup.configuration(options.mode ? { mode: options.mode } : {}, title);
      const sent = sentWith(text, configuration, options);
      if (!(await confirmTrust(configuration))) return false;
      const id = await conversationFor(configuration);
      // A new thread's attachments wait for its conversation.
      const refs: AttachmentRef[] = isAttaching ? await attachments.draft.uploadAll(id) : [];
      const chat = threadId === id && session ? session : chats.open(id);
      const outcome = await deliver(chat, text, refs.length ? { ...sent, attachments: refs } : sent);
      if (outcome === "accepted") attachments.draft.markSent(refs.map((ref) => ref.id));
      if (isShown.current) {
        if (!threadId) replace({ page: configuration.mode === "agent" ? "agent" : "chat", id });
      } else if (outcome === "accepted")
        // They went on while the attachments were uploaded: say so rather than pull them back.
        notify(configuration.title ? `Message sent to '${configuration.title}'.` : "Message sent.");
      else notify("The message was not sent. It is still in its thread.", "danger");
      return true;
    } catch (caught) {
      attachments.draft.release();
      if (isShown.current) changes.setError(errorText(caught));
      else notify(`The message was not sent. ${errorText(caught)}`, "danger");
      return false;
    } finally {
      setIsSending(false);
    }
  };

  return { send, isSending, attachmentBlock };
}
