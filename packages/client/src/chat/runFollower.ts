// Follows one run and writes its answer as an AI SDK stream. It reads and never acts: nothing here
// starts, approves or cancels anything.
import type { EventEnvelope } from "../dto/daemon";
import { EPHEMERAL_EVENTS } from "../dto/events";
import type { RuntimeSession } from "../dto/runtimeSession";
import type { SessionDetail } from "../dto/sessions";
import { AidexError, ErrorKind, toAidexError } from "../errors";
import { readFrom, readText, type ChatDaemon } from "./daemon";
import { connectionLost, type EventHub, type Follower } from "./eventHub";
import type { AidexChunk } from "./messages";
import { PartWriter } from "./partWriter";
import { isActive, type RunEnd, type RunModel } from "./runModel";

/** Live output is passed on at most this often. Give it to `useChat` as its `throttle`, too. */
export const CHAT_THROTTLE_MS = 40;
/** Waits before reading again what an event announced and the conversation did not have yet. */
const CATCH_UP_MS = [50, 100, 200, 400, 800] as const;

export const vaultLocked = (): AidexError =>
  new AidexError({
    code: "permission_denied",
    kind: ErrorKind.vaultLocked,
    message: "The vault was locked.",
  });

/** Why a follower stopped: the run ended, the connection or the vault did, or its reader left. */
export type Leaving = "ended" | "dropped" | "locked" | "left";

export type FollowerCallbacks = {
  /** Called once. */
  onClose: (how: Leaving) => void;
  onRead?: (session: SessionDetail) => void;
};

export class RunFollower implements Follower {
  readonly stream: ReadableStream<AidexChunk>;
  readonly #daemon: ChatDaemon;
  readonly #sessionId: string;
  readonly #on: FollowerCallbacks;
  #controller!: ReadableStreamDefaultController<AidexChunk>;
  #release?: () => void;
  #failure?: Error;
  #isClosed = false;

  /** Events that came before the run was known, or while the conversation is read. */
  readonly #queue: EventEnvelope[] = [];
  #model?: RunModel;
  #isWorking = false;
  #wantsRead = false;
  readonly #writer = new PartWriter();
  #metadata = "";
  #writtenAt = 0;
  #writeTimer?: ReturnType<typeof setTimeout>;
  #readTimer?: ReturnType<typeof setTimeout>;
  #catchUps = 0;
  #failedReads = 0;
  /** The run can wait for answers this has not heard of, or no longer wait for ones it has. */
  #missedOpen = false;
  /** An event said that the run ended this way. */
  #end?: RunEnd;

  constructor(daemon: ChatDaemon, sessionId: string, on: FollowerCallbacks) {
    this.#daemon = daemon;
    this.#sessionId = sessionId;
    this.#on = on;
    this.stream = new ReadableStream<AidexChunk>({
      start: (controller) => {
        this.#controller = controller;
      },
      // Whoever read the answer left. The run goes on.
      cancel: () => this.leave(),
    });
  }

  /** Follow the conversation from now on. Events wait until `follow` says which run they are for. */
  async attach(hub: EventHub, signal: AbortSignal | undefined): Promise<void> {
    signal?.throwIfAborted();
    signal?.addEventListener("abort", () => this.leave(), { once: true });
    const release = await hub.attach(this.#sessionId, this);
    if (this.#isClosed) release();
    else this.#release = release;
    this.throwIfFailed();
  }

  get isDropped(): boolean {
    return this.#failure instanceof TypeError;
  }

  throwIfFailed(): void {
    if (this.#failure) throw this.#failure;
  }

  /** Write the answer of `model`'s run, from its start. */
  follow(model: RunModel): void {
    this.#model = model;
    if (this.#isClosed) return this.#passOn();
    const { run } = model;
    this.#metadata = JSON.stringify(model.metadata);
    this.#controller.enqueue({
      type: "start",
      messageId: run.id,
      messageMetadata: model.metadata,
    });
    this.#write();
    void this.#work();
  }

  /** `model` was read when its run had already ended: write what it is and how it ended. */
  finish(model: RunModel, end: RunEnd): void {
    this.follow(model);
    this.#close(end);
  }

  event(envelope: EventEnvelope): void {
    this.#queue.push(envelope);
    void this.#work();
  }

  dropped(error: Error): void {
    this.#fail(error, "dropped");
  }

  locked(): void {
    this.#fail(vaultLocked(), "locked");
  }

  /** Stop listening. */
  leave(): void {
    if (this.#isClosed) return;
    this.#stop("left");
    try {
      this.#controller.close();
    } catch {
      // The reader cancelled the stream itself.
    }
  }

  /** Read the run again with what it waits for, which ends the answer if the run is over. */
  check(): Promise<void> {
    this.#wantsRead = true;
    this.#missedOpen = true;
    return this.#work();
  }

  /** Read a run some of whose events were missed into `model`. */
  catchUp(model: RunModel): Promise<void> {
    this.#missedOpen = true;
    return this.#read(model);
  }

  /** Read what is saved of the run into `model`. */
  async #read(model: RunModel): Promise<void> {
    const session = await readFrom(this.#daemon, this.#sessionId, model.from);
    const { kept, read } = model.merge(session);
    const messages = [...kept];
    for (const message of read) {
      const isWhole = message.role !== "assistant" || !message.content_truncated;
      const content = isWhole
        ? message.content
        : (model.textOf(message, messages) ??
          (await readText(this.#daemon, this.#sessionId, message.original_index)));
      messages.push(isWhole ? message : { ...message, content, content_truncated: false });
    }
    const open = this.#missedOpen ? await this.#readOpen() : undefined;
    if (this.#isClosed) return;
    model.save(session, messages, this.#queue);
    // Every event that came since waits in the queue, so this takes nothing back that is newer.
    if (open) model.open(open);
    this.#on.onRead?.(session);
  }

  /**
   * What waits in the run besides its approvals. Without an answer the run is still shown, with what
   * is known, and the next read asks again.
   */
  async #readOpen(): Promise<RuntimeSession | undefined> {
    this.#missedOpen = false;
    try {
      return await this.#daemon.call("runtime.session.get", { session_id: this.#sessionId });
    } catch (error) {
      this.#missedOpen = true;
      if (toAidexError(error).is(ErrorKind.vaultLocked)) throw error;
      return undefined;
    }
  }

  /**
   * Takes the events in order. One that announces something saved is followed by a read, and the
   * events after it wait for that, so an answer grows at its end and seldom has to be rewritten.
   */
  async #work(): Promise<void> {
    const model = this.#model;
    if (!model || this.#isWorking || this.#isClosed) return;
    this.#isWorking = true;
    try {
      while (!this.#isClosed && (this.#queue.length || this.#wantsRead)) {
        let read = this.#wantsRead;
        this.#wantsRead = false;
        while (this.#queue.length) {
          // What a run writes after a call is shown after it, so that call has to be read first.
          if (read && EPHEMERAL_EVENTS.has(this.#queue[0].event.type)) break;
          const effect = model.apply(this.#queue.shift() as EventEnvelope);
          if (effect.starts && this.#end === "interrupted") this.#end = undefined;
          this.#end ??= effect.end;
          if (!effect.read) continue;
          read = true;
          this.#catchUps = 0;
        }
        if (read) await this.#tryRead(model);
        // An answer is what was saved, so it is only finished once that was read. An end is not told
        // when the daemon stopped and came back: then only the saved status says so.
        const end = this.#end ?? (isActive(model.run) ? undefined : (model.run.status as RunEnd));
        if (end && !this.#failedReads) {
          // An event that is left can say that the run was resumed.
          if (!this.#queue.length) this.#close(end);
          continue;
        }
        if (read) this.#write();
        else this.#writeSoon();
        this.#readAgainSoon(model, read);
      }
    } finally {
      this.#isWorking = false;
    }
  }

  /** A read that fails is tried again a few times. After that, this no longer knows the run. */
  async #tryRead(model: RunModel): Promise<void> {
    try {
      await this.#read(model);
      this.#failedReads = 0;
    } catch (error) {
      this.#failedReads += 1;
      if (toAidexError(error).is(ErrorKind.vaultLocked)) this.locked();
      else if (this.#failedReads > CATCH_UP_MS.length) this.dropped(connectionLost(error));
    }
  }

  /**
   * Read again soon while the conversation is behind the events, which are sent just before what
   * they announce is saved. It stops by itself: after the last wait only new events lead to a read.
   */
  #readAgainSoon(model: RunModel, hasRead: boolean): void {
    if (this.#isClosed || this.#readTimer !== undefined) return;
    if (this.#failedReads) return this.#readIn(CATCH_UP_MS[this.#failedReads - 1]);
    if (!model.isBehind) {
      this.#catchUps = 0;
      return;
    }
    if (!hasRead) this.#catchUps = Math.min(this.#catchUps, CATCH_UP_MS.length - 1);
    if (this.#catchUps >= CATCH_UP_MS.length) return;
    this.#readIn(CATCH_UP_MS[this.#catchUps]);
    this.#catchUps += 1;
  }

  #readIn(wait: number): void {
    this.#readTimer = setTimeout(() => {
      this.#readTimer = undefined;
      this.#wantsRead = true;
      void this.#work();
    }, wait);
  }

  #writeSoon(): void {
    if (this.#isClosed || this.#writeTimer !== undefined) return;
    const wait = this.#writtenAt + CHAT_THROTTLE_MS - Date.now();
    if (wait <= 0) return this.#write();
    this.#writeTimer = setTimeout(() => {
      this.#writeTimer = undefined;
      // The events of a read in progress are written when it is done.
      if (!this.#isWorking) this.#write();
    }, wait);
  }

  #write(): void {
    if (this.#isClosed || !this.#model) return;
    this.#writtenAt = Date.now();
    for (const chunk of this.#writer.write(this.#model.parts)) this.#controller.enqueue(chunk);
    const { metadata } = this.#model;
    const next = JSON.stringify(metadata);
    if (next === this.#metadata) return;
    this.#metadata = next;
    this.#controller.enqueue({ type: "message-metadata", messageMetadata: metadata });
  }

  #close(end: RunEnd): void {
    if (this.#isClosed || !this.#model) return;
    this.#model.end(end);
    this.#write();
    this.#stop("ended");
    const { error } = this.#model.run;
    if (end === "failed")
      this.#controller.enqueue({ type: "error", errorText: error ?? "The run failed." });
    else if (end === "cancelled") this.#controller.enqueue({ type: "abort" });
    else
      this.#controller.enqueue({
        type: "finish",
        finishReason: end === "completed" ? "stop" : "interrupted",
      });
    this.#controller.close();
  }

  #fail(error: Error, how: "dropped" | "locked"): void {
    if (this.#isClosed) return;
    this.#failure = error;
    this.#stop(how);
    this.#passOn();
    this.#controller.error(error);
  }

  /**
   * Tell the model what was heard before the connection was lost: it goes on with the next follower,
   * and none of this is sent again.
   */
  #passOn(): void {
    if (this.isDropped && this.#model)
      for (const envelope of this.#queue.splice(0)) this.#model.apply(envelope);
  }

  #stop(how: Leaving): void {
    this.#isClosed = true;
    clearTimeout(this.#writeTimer);
    clearTimeout(this.#readTimer);
    this.#release?.();
    this.#on.onClose(how);
  }
}
