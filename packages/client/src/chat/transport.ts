// The AI SDK's transport over the daemon: a message starts a run, and the run's events and saved
// messages become the stream of its answer. The daemon owns the run: it goes on when nobody listens,
// and nothing here sends, approves or cancels unless a caller asked for exactly that.
import type { ChatTransport } from "ai";
import { ATTACHMENT_ONLY_CONTENT } from "../dto/attachments";
import type { Run, SendParams, SessionDetail } from "../dto/sessions";
import { rpcDaemon, type ChatDaemon } from "./daemon";
import { EventHub } from "./eventHub";
import type { AidexChunk, AidexMessage } from "./messages";
import { RunFollower, type Leaving } from "./runFollower";
import { activeOf, isActive, RunModel, type RunEnd } from "./runModel";

type SendOptions = Parameters<ChatTransport<AidexMessage>["sendMessages"]>[0];
type ReconnectOptions = Parameters<ChatTransport<AidexMessage>["reconnectToStream"]>[0];

/** What a chat follows. `run` waits for the daemon to accept the message, or to refuse it. */
type Following = {
  follower: RunFollower;
  run: Promise<Run | undefined>;
  setRun: (run: Run | undefined) => void;
  model?: RunModel;
};

export type TransportOptions = {
  daemon?: ChatDaemon;
  /** Each time the conversation of a followed run was read, with the messages that were read. */
  onRead?: (session: SessionDetail) => void;
};

/** `message.send` for a user message. Its id is the command id, so sending it again starts nothing. */
export function sendParams(session_id: string, { id, parts, metadata }: AidexMessage): SendParams {
  const { skills, attachments, web_search } = metadata?.sent ?? {};
  const text = parts.map((part) => (part.type === "text" ? part.text : "")).join("");
  return {
    session_id,
    command_id: id,
    content: text === ATTACHMENT_ONLY_CONTENT && attachments?.length ? "" : text,
    ...(skills?.length ? { skills } : {}),
    ...(attachments?.length ? { attachments: attachments.map((attachment) => attachment.id) } : {}),
    ...(web_search ? { web_search } : {}),
  };
}

/** A chat's id is the conversation's id. One transport serves any number of chats. */
export class AidexChatTransport implements ChatTransport<AidexMessage> {
  /** `reconnectToStream` writes the whole answer again. */
  readonly resumeStreamIsReplay = true;
  readonly hub: EventHub;
  readonly daemon: ChatDaemon;
  readonly #onRead?: (session: SessionDetail) => void;
  /** What each chat follows, or followed last if it stopped before the run ended. */
  readonly #following = new Map<string, Following>();
  /** Runs whose connection was lost, with what is known of them. */
  readonly #cutOff = new Map<string, RunModel>();
  /** Messages that were sent before: their run may have come further than its start. */
  readonly #sent = new Set<string>();

  constructor({ daemon = rpcDaemon, onRead }: TransportOptions = {}) {
    this.daemon = daemon;
    this.#onRead = onRead;
    this.hub = new EventHub(daemon);
  }

  /** The run a chat follows, or followed when it stopped listening or lost its connection. */
  followed(chatId: string): Run | undefined {
    return (this.#following.get(chatId)?.model ?? this.#cutOff.get(chatId))?.run;
  }

  /** `followed`, or the run of a message on its way, once the daemon accepted it. */
  async runOf(chatId: string): Promise<Run | undefined> {
    return this.followed(chatId) ?? (await this.#following.get(chatId)?.run);
  }

  isCutOff(chatId: string): boolean {
    return this.#cutOff.has(chatId);
  }

  /** Read the run a chat follows again. Its answer ends if the run is over, whoever ended it. */
  async check(chatId: string): Promise<void> {
    await this.#following.get(chatId)?.follower.check();
  }

  /** Stop following a conversation's run, and drop what is known of it, unless it is `kept`. */
  forget(chatId: string, kept?: string): void {
    const following = this.#following.get(chatId);
    const known = following?.model ?? this.#cutOff.get(chatId);
    if (kept !== undefined && known?.run.id === kept) return;
    following?.follower.leave();
    this.#following.delete(chatId);
    this.#cutOff.delete(chatId);
  }

  async sendMessages({
    trigger,
    chatId,
    messageId,
    messages,
    abortSignal,
  }: SendOptions): Promise<ReadableStream<AidexChunk>> {
    const message = messages.at(-1);
    // Every other request is one the SDK makes from what it knows: writing an answer again, or going
    // on after an approval. The daemon does that itself.
    if (trigger !== "submit-message" || messageId !== undefined || message?.role !== "user")
      throw new Error("Only a new message can be sent.");
    this.#cutOff.delete(chatId);
    const following = this.#start(chatId);
    const { follower } = following;
    try {
      // Subscribed first: the run can write before the answer to `message.send` arrives.
      await follower.attach(this.hub, abortSignal);
      const isNew = !this.#sent.has(message.id);
      this.#sent.add(message.id);
      const accepted = await this.daemon.call("message.send", sendParams(chatId, message));
      following.setRun(accepted);
      const model = new RunModel(await this.#placed(accepted), isNew);
      following.model = model;
      if (isNew) follower.follow(model);
      else await this.#resume(follower, model);
      this.#keepIfCut(chatId, following);
      return follower.stream;
    } catch (error) {
      following.setRun(undefined);
      follower.leave();
      throw error;
    }
  }

  async reconnectToStream({
    chatId,
    abortSignal,
  }: ReconnectOptions): Promise<ReadableStream<AidexChunk> | null> {
    const following = this.#start(chatId);
    const { follower } = following;
    try {
      await follower.attach(this.hub, abortSignal);
      const known = this.#cutOff.get(chatId);
      known?.interrupt();
      const model = known ?? (await this.#activeRun(chatId));
      following.setRun(model?.run);
      if (!model) {
        follower.leave();
        return null;
      }
      following.model = model;
      await this.#resume(follower, model);
      this.#cutOff.delete(chatId);
      this.#keepIfCut(chatId, following);
      return follower.stream;
    } catch (error) {
      following.setRun(undefined);
      follower.leave();
      throw error;
    }
  }

  #start(chatId: string): Following {
    // One answer at a time: whatever followed this conversation before makes way.
    this.#following.get(chatId)?.follower.leave();
    const onClose = (how: Leaving) => {
      const isKnown = how === "left" || how === "dropped";
      if (!isKnown && this.#following.get(chatId) === following) this.#following.delete(chatId);
      if (how === "dropped" && following.model) this.#cutOff.set(chatId, following.model);
      if (how === "locked") this.#cutOff.delete(chatId);
    };
    const follower = new RunFollower(this.daemon, chatId, { onClose, onRead: this.#onRead });
    let setRun!: Following["setRun"];
    const run = new Promise<Run | undefined>((resolve) => (setRun = resolve));
    const following: Following = { follower, run, setRun };
    this.#following.set(chatId, following);
    return following;
  }

  /** The connection can be lost while the run is being asked for. */
  #keepIfCut(chatId: string, { follower, model }: Following): void {
    if (!follower.isDropped || !model) return;
    this.#cutOff.set(chatId, model);
    follower.throwIfFailed();
  }

  async #resume(follower: RunFollower, model: RunModel): Promise<void> {
    await follower.catchUp(model);
    if (isActive(model.run)) follower.follow(model);
    else follower.finish(model, model.run.status as RunEnd);
  }

  async #activeRun(chatId: string): Promise<RunModel | undefined> {
    const run = activeOf(
      await this.daemon.call("conversation.get", { id: chatId, message_limit: 1 }),
    );
    return run && new RunModel(await this.#placed(run), false);
  }

  /** A run recorded by an older daemon does not say which message it answers: the newest one. */
  async #placed(run: Run): Promise<Run> {
    if (run.message_index !== undefined) return run;
    const { messages } = await this.daemon.call("conversation.get", { id: run.session_id });
    const asked = messages.findLast(({ role }) => role === "user");
    return { ...run, message_index: asked?.original_index };
  }
}
