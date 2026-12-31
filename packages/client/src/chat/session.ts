// One open conversation: its chat, what is saved of it, and what a person can do with it.
import { Chat } from "@ai-sdk/react";
import { ATTACHMENT_ONLY_CONTENT } from "../dto/attachments";
import type { EventEnvelope } from "../dto/daemon";
import type { RuntimeReply } from "../dto/runtimeSession";
import type { Approval, Run, SessionDetail } from "../dto/sessions";
import { toAidexError, type AidexError } from "../errors";
import { readNewest, readOlder, withTexts, type ChatDaemon } from "./daemon";
import type { Follower } from "./eventHub";
import { toMessages } from "./history";
import type { AidexMessage, SentWith } from "./messages";
import { vaultLocked } from "./runFollower";
import { activeOf, isActive, isRoot } from "./runModel";
import { sendParams, type AidexChatTransport } from "./transport";

/** The conversation without its messages, which are in the chat. */
export type Conversation = Omit<SessionDetail, "messages" | "messages_offset">;

export type ChatSessionState = {
  /** `locked` is final. `ChatRegistry.unlock` lets the conversation be opened anew. */
  phase: "loading" | "ready" | "failed" | "locked";
  /** Why the conversation could not be read. */
  error?: AidexError;
  conversation?: Conversation;
  /** A message the daemon refused, or did not answer. `chat.error` says why, if it was followed. */
  unsent?: AidexMessage;
  /** Whether there are messages before the first one shown. */
  older: "none" | "available" | "loading";
  /** What happens in the conversation is followed, also when its last run was given up. */
  isFollowing: boolean;
};

const INITIAL: ChatSessionState = { phase: "loading", older: "none", isFollowing: false };

/**
 * Lives outside React, so leaving a screen stops nothing: pass `chat` to `useChat` and `subscribe`
 * with `state` to `useSyncExternalStore`. Each action does what its name says once, when it is
 * called. An answered approval shows once the daemon says so, not before.
 */
export class ChatSession {
  readonly id: string;
  readonly chat: Chat<AidexMessage>;
  readonly #daemon: ChatDaemon;
  readonly #transport: AidexChatTransport;
  readonly #listeners = new Set<() => void>();
  #state = INITIAL;
  #release?: () => void;
  #loading?: Promise<void>;
  /** Locked or let go of: nothing is read or followed any more. */
  #isOver = false;
  /** The active run was read, and its answer is about to be followed. */
  #isResuming = false;
  /** Counts what makes a read in progress out of date. */
  #reads = 0;
  /** Messages from older pages, and where the newest page starts. */
  #older: AidexMessage[] = [];
  #olderFrom = 0;
  #newestFrom = Infinity;
  /** The id a message was sent with, by its place in the conversation. */
  readonly #sentIds = new Map<number, string>();
  /** How many messages there were when the unsent one was sent. */
  #unsentAfter = 0;
  /** Runs that started, and were neither read nor followed since. */
  readonly #started = new Set<string>();
  /** Someone asked for the read in progress, or for the next one. */
  #isAsked = false;

  constructor(id: string, transport: AidexChatTransport) {
    this.id = id;
    this.#daemon = transport.daemon;
    this.#transport = transport;
    this.chat = new Chat<AidexMessage>({
      id,
      transport,
      generateId: () => crypto.randomUUID(),
      onFinish: ({ isDisconnect }) => {
        this.#isResuming = false;
        // The start of the run this was about is no news, however that ended or was left.
        const run = this.#transport.followed(id) ?? this.chat.lastMessage?.metadata?.run;
        if (run) this.#started.delete(run.id);
        // A lost connection stays lost until `reconnect`.
        if (!isDisconnect && this.#started.size) void this.#read();
      },
    });
  }

  get state(): ChatSessionState {
    return this.#state;
  }

  subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => void this.#listeners.delete(listener);
  };

  #set(state: Partial<ChatSessionState>): void {
    if (this.#state.phase === "locked") return;
    this.#state = { ...this.#state, ...state };
    for (const listener of this.#listeners) listener();
  }

  get #isBusy(): boolean {
    const { status } = this.chat;
    return this.#isResuming || status === "submitted" || status === "streaming";
  }

  /**
   * More can have happened than is shown: the last read failed, or the last answer or the
   * conversation is not followed.
   */
  get #isBehind(): boolean {
    if (this.#isBusy) return false;
    const { phase, isFollowing } = this.#state;
    const { role, metadata } = this.chat.lastMessage ?? {};
    const isOpen = metadata?.run ? isActive(metadata.run) : role === "user";
    return phase === "failed" || isOpen || !isFollowing;
  }

  /**
   * Read the newest messages, and follow the run that is working on them, if any. While a run is
   * followed, only that run is read again: it can be over without an event that says so.
   */
  load(): Promise<void> {
    this.#isAsked = true;
    return this.#read();
  }

  /** `load`, but a run that was left on purpose stays left unless someone asked for it. */
  #read(): Promise<void> {
    this.#loading ??= this.#load().finally(() => {
      this.#loading = undefined;
      this.#isAsked = false;
      if (this.#started.size && !this.#isBusy && !this.#isOver) void this.#read();
    });
    return this.#loading;
  }

  async #load(): Promise<void> {
    if (this.#isOver) return;
    if (this.#isBusy) return this.#transport.check(this.id);
    this.#reads += 1;
    const read = this.#reads;
    await this.#listen();
    const heard = [...this.#started];
    const forgetHeard = () => heard.forEach((run) => this.#started.delete(run));
    try {
      const session = await readNewest(this.#daemon, this.id, this.#newestFrom);
      const active = activeOf(session);
      if (active && !this.#isAsked && active.id === this.#transport.followed(this.id)?.id)
        return forgetHeard();
      const messages = await withTexts(this.#daemon, this.id, session.messages);
      // Something newer happened meanwhile: a message was sent, or a lost run is followed again.
      if (read !== this.#reads || this.#isBusy) return;
      forgetHeard();
      const last = this.chat.lastMessage?.id;
      this.#take(session, messages);
      // What went wrong last stays said until someone asks again, or something newer is shown.
      const isNew = this.#isAsked || this.chat.lastMessage?.id !== last;
      if (isNew && !this.#state.unsent) this.chat.clearError();
      // A run that ended since is not what there is to go on with.
      this.#transport.forget(this.id, active?.id);
      if (active) void this.#resume();
    } catch (caught) {
      if (read !== this.#reads) return;
      forgetHeard();
      this.#set({ phase: "failed", error: toAidexError(caught) });
    }
  }

  /** Follow the run that works on the conversation. Resolves when its answer ended. */
  async #resume(): Promise<void> {
    this.#isResuming = true;
    await this.#listen();
    if (!this.#isOver) await this.chat.resumeStream();
    if (!this.#isResuming) return;
    this.#isResuming = false;
    // There was nothing to follow any more: the run ended just before. Or it was left right away.
    const wasLeft = this.#transport.followed(this.id) !== undefined;
    if (this.chat.status === "ready" && !wasLeft) await this.load();
  }

  /** Take what a read says about the conversation besides its messages. */
  update({ messages: _, messages_offset: __, ...conversation }: SessionDetail): void {
    // The children of a run are part of its answer.
    for (const run of conversation.runs) if (!isRoot(run)) this.#started.delete(run.id);
    this.#set({ conversation });
  }

  #take(session: SessionDetail, messages: SessionDetail["messages"]): void {
    const { messages_offset } = session;
    this.update(session);
    this.#findUnsent(messages);
    const shown = new Map(this.chat.messages.map((message) => [message.id, message]));
    const saved = toMessages({ ...session, messages }, (index) => this.#sentIds.get(index));
    // An answer that was followed to its end shows more than what is saved, such as its reasoning.
    const newest = saved.map((message) => {
      const known = shown.get(message.id);
      return known && isAsSaved(known, message) ? known : message;
    });
    if (this.#newestFrom === Infinity) this.#olderFrom = messages_offset;
    this.#newestFrom = messages_offset;
    this.chat.messages = [...this.#older, ...newest];
    this.#set({
      phase: "ready",
      error: undefined,
      ...(this.#state.older === "loading"
        ? {}
        : { older: this.#olderFrom > 0 ? "available" : "none" }),
    });
  }

  /** The daemon can have a message although its answer to it was lost: then it is not unsent. */
  #findUnsent(messages: SessionDetail["messages"]): void {
    const { unsent } = this.#state;
    if (!unsent) return;
    const text = sendParams(this.id, unsent).content || ATTACHMENT_ONLY_CONTENT;
    const found = messages.find(
      ({ role, content, original_index: index }) =>
        role === "user" &&
        content === text &&
        index >= this.#unsentAfter &&
        !this.#sentIds.has(index),
    );
    if (!found) return;
    this.#sentIds.set(found.original_index, unsent.id);
    this.#set({ unsent: undefined });
  }

  /** Put the page before the first message shown in front of it. */
  async loadOlder(): Promise<void> {
    const { conversation, older } = this.#state;
    if (older !== "available" || !conversation) return;
    this.#set({ older: "loading" });
    try {
      const page = await readOlder(this.#daemon, this.id, this.#olderFrom);
      const messages = await withTexts(this.#daemon, this.id, page.messages);
      if (this.#isOver) return;
      const found = toMessages({ ...conversation, messages }, (index) => this.#sentIds.get(index));
      this.#older = [...found, ...this.#older];
      this.#olderFrom = page.offset;
      this.chat.messages = [...found, ...this.chat.messages];
      this.#set({ older: page.offset > 0 ? "available" : "none" });
    } catch (caught) {
      this.#set({ older: "available" });
      throw toAidexError(caught);
    }
  }

  /**
   * Send a new message. Resolves when its answer ended; `chat.status` and `chat.error` tell how.
   * Throws, and sends nothing, while the last message is unsent or still being answered, or when
   * what happened meanwhile cannot be read. `onAccepted`: the daemon has the message.
   */
  async send(text: string, sent: SentWith = {}, onAccepted?: () => void): Promise<void> {
    // Whatever happened meanwhile comes before a new message.
    if (this.#isBehind) await this.load();
    else if (this.#loading) await this.#loading;
    this.#requireIdle();
    if (this.#state.unsent)
      throw new Error("The last message was not sent. Send it again or take it back first.");
    const message: AidexMessage = {
      id: crypto.randomUUID(),
      role: "user",
      parts: text ? [{ type: "text", text }] : [],
      metadata: { sent },
    };
    await this.#sending(message, onAccepted);
  }

  /** Send the unsent message once more. The daemon answers one message once. */
  async resend(): Promise<void> {
    if (this.#state.phase === "failed") await this.load();
    else if (this.#loading) await this.#loading;
    // The daemon had it all along, and its answer is shown already.
    if (this.#state.phase === "ready" && !this.#state.unsent) return;
    this.#requireIdle();
    const message = this.takeBack();
    if (message) await this.#sending(message);
  }

  /** Take the unsent message to write it again, or to leave it. */
  takeBack(): AidexMessage | undefined {
    const { unsent } = this.#state;
    if (!unsent) return undefined;
    this.#set({ unsent: undefined });
    this.chat.clearError();
    return unsent;
  }

  /** A new message goes on from what is known: nothing is, once a read failed. */
  #requireIdle(): void {
    const { phase, error } = this.#state;
    if (phase === "locked") throw vaultLocked();
    if (this.#isOver) throw new Error("This conversation was closed.");
    if (phase === "failed") throw error;
    if (this.#isBusy) throw new Error("This conversation is still working on the last message.");
  }

  async #sending(message: AidexMessage, onAccepted?: () => void): Promise<void> {
    // A read that began earlier does not know this message.
    this.#reads += 1;
    this.#unsentAfter = this.#state.conversation?.total_messages ?? 0;
    void this.#listen();
    const answered = this.chat.sendMessage(message);
    const accepted = this.#transport.runOf(this.id);
    void accepted.then((run) => {
      if (run?.message_index !== undefined) this.#sentIds.set(run.message_index, message.id);
      if (run) onAccepted?.();
    });
    await answered;
    // The list holds what the daemon has. What it does not have is kept next to it.
    if ((await accepted) || this.chat.lastMessage?.id !== message.id) return;
    this.chat.messages = this.chat.messages.slice(0, -1);
    this.#set({ unsent: message });
  }

  /**
   * Stop the run, whether it is followed or not. Its answer ends when the daemon says that it was
   * cancelled, or that it was over before.
   */
  async stop(): Promise<void> {
    if (this.#loading) await this.#loading;
    const run = (await this.#transport.runOf(this.id)) ?? (await this.#activeRun());
    if (run) await this.#daemon.call("run.cancel", { id: run.id });
    const shown = this.chat.lastMessage?.metadata?.run;
    const isShown = shown && !isActive(shown) && (!run || run.id === shown.id);
    if (!isShown) await this.reconnect();
  }

  /** The run that works on the conversation now, by what the daemon says. */
  async #activeRun(): Promise<Run | undefined> {
    const params = { id: this.id, message_limit: 1 };
    return activeOf(await this.#daemon.call("conversation.get", params));
  }

  /**
   * Follow the conversation again after a lost connection, or after `chat.stop()`, which only stops
   * following: the run goes on, and this shows what it did. While a run is followed, this is `load`.
   */
  async reconnect(): Promise<void> {
    if (this.#isOver) return;
    const isKnown = this.#state.phase === "ready" && this.#transport.isCutOff(this.id);
    if (this.#isBusy || !isKnown) return this.load();
    void this.#resume();
  }

  /** Answer the request a run waits for, as it was shown. */
  async respond({ id, fingerprint }: Approval, approved: boolean): Promise<void> {
    const command_id = crypto.randomUUID();
    await this.#answering(
      this.#daemon.call("approval.respond", { id, fingerprint, approved, command_id }),
    );
  }

  /** Answer the questions a run asked with `request_id`, or go on without an answer. */
  async reply(request_id: string, reply: RuntimeReply): Promise<void> {
    const params = { session_id: this.id, request_id, reply };
    await this.#answering(this.#daemon.call("runtime.session.answer", params));
  }

  /** The daemon also refuses because the run does not wait any more, which then has to show. */
  async #answering(answer: Promise<unknown>): Promise<void> {
    try {
      await answer;
    } finally {
      await this.reconnect();
    }
  }

  /** Take back everything that was decrypted. */
  lock(): void {
    if (this.#state.phase === "locked") return;
    this.#leave();
    this.#older = [];
    const nothing = { conversation: undefined, unsent: undefined, error: undefined };
    this.#set({ ...INITIAL, ...nothing, phase: "locked" });
    const empty = () => {
      this.chat.messages = [];
      // Why a run failed is as private as what it wrote.
      this.chat.clearError();
    };
    // Stopped first: a chunk that is on its way must not bring the answer back.
    const stopped = this.chat.stop();
    empty();
    void stopped.then(empty);
  }

  /** Let go of the conversation. */
  close(): void {
    this.#leave();
    void this.chat.stop();
  }

  #leave(): void {
    this.#isOver = true;
    this.#reads += 1;
    this.#started.clear();
    this.#unlisten();
    this.#transport.forget(this.id);
  }

  /** Hear of runs that others start. A conversation is shown without it, too: `isFollowing` tells. */
  async #listen(): Promise<void> {
    if (this.#release || this.#isOver) return;
    let isLost = false;
    const follower: Follower = {
      event: (envelope) => this.#hear(envelope),
      dropped: () => {
        isLost = true;
        this.#unlisten();
      },
      locked: () => this.lock(),
    };
    const release = await this.#transport.hub.attach(this.id, follower).catch(() => undefined);
    if (!release || isLost || this.#release || this.#isOver) return release?.();
    this.#release = release;
    this.#set({ isFollowing: true });
  }

  #unlisten(): void {
    this.#release?.();
    this.#release = undefined;
    if (this.#state.isFollowing) this.#set({ isFollowing: false });
  }

  /** A run this chat did not start, by another program or a resume: show what it is about. */
  #hear({ event }: EventEnvelope): void {
    if (event.type !== "task.started") return;
    this.#started.add(String(event.data?.task_id));
    if (!this.#isBusy && !this.#loading) void this.#read();
  }
}

/** Whether an answer on the screen ended the way it is saved. A run that was resumed went on since. */
function isAsSaved({ metadata }: AidexMessage, saved: AidexMessage): boolean {
  const run = metadata?.run;
  const now = saved.metadata?.run;
  if (!run || !now || isActive(run)) return false;
  return run.status === now.status && run.updated_at === now.updated_at;
}
