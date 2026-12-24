// Providers can give the calls of every message the same ids, and the daemon counts the calls of a
// message when a provider gives none: the first is `call_0` each time.
import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { call } from "../testing/desktop/nativeView";
import { toMessages } from "./history";
import { approvalOf, toolDetails, type AidexMessage } from "./messages";
import { newCommand, openChats, openOlder, outline, settle, textOf, toolsOf, until } from "./openChats";
import { createChatRegistry } from "./registry";
import type { ChatSession } from "./session";

const ID = "session_CHAT";
type Chats = ReturnType<typeof openChats>;

/** Follow the conversation, whose run waits for a request or works. */
async function opened({ registry }: Pick<Chats, "registry">) {
  const session = registry.open(ID);
  await until(() => session.state.phase === "ready", "the conversation is read");
  return session;
}

/** What a run does on a drive, step by step, with the events the daemon sends about it. */
function runner({ script, emit }: Chats, run: string) {
  let steps = 0;
  const tell = (type: string, more = {}) =>
    emit(ID, { type, data: { call_id: `event_${steps}`, stored_call_id: "call_0", ...more } });
  return {
    /** The run makes one call, which needs approval. */
    ask: (command: string) => {
      steps += 1;
      const { approval, ...asked } = newCommand(run);
      const args = { ...(approval.arguments as object), command };
      const made = call("call_0", "shell_exec", { command, args: ["test"] });
      const request = { ...approval, id: `approval_STEP${steps}`, arguments: args };
      const outcome = { result: `ran ${command}` };
      tell("tool.requested", { tool_id: "shell.exec", summary: "", risk: "medium" });
      script.callTools(run, [{ ...asked, call: made, approval: request, outcome }], `Step ${steps}. `);
      return request.id;
    },
    /** The call that was approved runs. */
    go: () => {
      tell("tool.started");
      tell("tool.completed", { duration_ms: steps, summary: "" });
      script.proceed(run);
    },
    tell,
  };
}

/** Each call shown: its command, how it is, and the request made for it. */
const shown = (message: AidexMessage | undefined) =>
  toolsOf(message).map((part) => [
    (part.input as { command?: string }).command,
    part.state,
    approvalOf(part)?.id,
  ]);
const idsOf = (message: AidexMessage | undefined) =>
  toolsOf(message).map(({ toolCallId }) => toolCallId);

/** Every call has an id of its own, and all is shown as it is once the conversation is read again. */
async function assertAsSaved({ chat }: ChatSession, { daemon }: Pick<Chats, "daemon">) {
  const again = toMessages(await daemon.call("conversation.get", { id: ID })).at(-1);
  const answer = chat.lastMessage;
  assert.deepEqual(outline(answer), outline(again));
  assert.deepEqual(shown(answer), shown(again));
  assert.deepEqual(idsOf(answer), idsOf(again));
  assert.equal(new Set(idsOf(answer)).size, idsOf(answer).length);
  assert.ok(toolsOf(answer).every((part) => toolDetails(part).call_id === "call_0"));
}

for (const [daemon, open] of [["the daemon", openChats], ["an older daemon", openOlder]] as const)
  describe(`calls with one id for each message, on ${daemon}`, () => {
    it("are each shown with the request made for them", async () => {
      const chats = open();
      const session = await opened(chats);
      const answered = session.send("Go on");
      await until(() => session.chat.lastMessage?.role === "assistant");
      const { ask, go } = runner(chats, session.chat.lastMessage?.id as string);
      // The same command again is a request of its own.
      const commands = ["build", "test", "test", "clean"];
      const seen: unknown[][] = [];
      for (const [step, command] of commands.entries()) {
        const id = ask(command);
        await until(() => shown(session.chat.lastMessage).length > step, `step ${step} is shown`);
        await settle();
        const asking = [command, "approval-requested", id];
        assert.deepEqual(shown(session.chat.lastMessage), [...seen, asking]);

        const isApproved = step !== 1;
        const waiting = approvalOf(toolsOf(session.chat.lastMessage)[step]);
        assert.ok(waiting);
        await session.respond(waiting, isApproved);
        if (isApproved) go();
        else chats.script.proceed(session.chat.lastMessage?.id as string);
        seen.push([command, isApproved ? "output-available" : "output-denied", id]);
        await until(() => shown(session.chat.lastMessage)[step]?.[1] === seen[step][1]);
      }
      chats.script.finish(session.chat.lastMessage?.id as string, { reply: "Done." });
      await answered;
      assert.deepEqual(shown(session.chat.lastMessage), seen);
      assert.equal(textOf(session.chat.lastMessage), "Step 1. Step 2. Step 3. Step 4. Done.");
      await assertAsSaved(session, chats);
      const did = chats.acts().map(({ method }) => method);
      assert.deepEqual(did, ["message.send", ...commands.map(() => "approval.respond")]);
    });

    it("are each shown while they run, when they need no request", async () => {
      const chats = open();
      const { script } = chats;
      const session = await opened(chats);
      const answered = session.send("Go on");
      await until(() => session.chat.lastMessage?.role === "assistant");
      const run = session.chat.lastMessage?.id as string;
      const files = ["a.ts", "b.ts", "c.ts"];
      const progress = () =>
        toolsOf(session.chat.lastMessage).map((part) => toolDetails(part).progress?.state);
      const done: string[] = [];
      for (const path of files) {
        script.callTools(run, [{ call: call("call_0", "fs_read", { path }) }], `${path}: `);
        script.begin(run, { named: true });
        await until(() => progress().length > done.length, `${path} is shown`);
        await settle();
        assert.deepEqual(progress(), [...done, "running"]);
        script.answer(run, `text of ${path}`);
        done.push("completed");
        await until(() => toolsOf(session.chat.lastMessage).at(-1)?.state === "output-available");
        assert.deepEqual(progress(), done);
      }
      assert.deepEqual(
        toolsOf(session.chat.lastMessage).map(({ input, output }) => [input, output]),
        files.map((path) => [{ path }, `text of ${path}`]),
      );
      script.finish(run, { reply: "Done." });
      await answered;
      await assertAsSaved(session, chats);
    });

    it("are all there for a chat that joins the run between them", async () => {
      const chats = open();
      const { script, daemon, host } = chats;
      const sent = { session_id: ID, command_id: "elsewhere", content: "Go on" };
      const { id: run } = await daemon.call("message.send", sent);
      const { ask, go } = runner(chats, run);
      const respond = (id: string, session: ChatSession) => {
        const waiting = session.state.conversation?.approvals.find((one) => one.id === id);
        assert.ok(waiting);
        return session.respond(waiting, true);
      };
      const first = await opened(chats);
      await until(() => first.chat.status !== "ready");
      const answers: string[] = [ask("build")];
      await until(() => first.state.conversation?.approvals.some(({ id }) => id === answers[0]));
      await respond(answers[0], first);
      go();
      answers.push(ask("test"));

      const joined = await opened({ registry: createChatRegistry(daemon) });
      const done = ["build", "output-available", answers[0]];
      for (const { chat } of [first, joined]) {
        await until(() => toolsOf(chat.lastMessage).length === 2);
        await settle();
        const waiting = ["test", "approval-requested", answers[1]];
        assert.deepEqual(shown(chat.lastMessage), [done, waiting]);
      }
      // The connection is lost, and the run goes on to its third call meanwhile.
      host.endSubscriptions("closed");
      await until(() => joined.chat.status === "error");
      await daemon.call("approval.respond", {
        id: answers[1],
        fingerprint: approvalOf(toolsOf(joined.chat.lastMessage)[1])?.fingerprint as string,
        approved: true,
        command_id: "elsewhere",
      });
      go();
      answers.push(ask("test"));
      void joined.reconnect();
      void first.reconnect();
      for (const { chat } of [first, joined]) {
        await until(() => toolsOf(chat.lastMessage).length === 3, "all three are shown");
        await settle();
        assert.deepEqual(shown(chat.lastMessage), [
          done,
          ["test", "output-available", answers[1]],
          ["test", "approval-requested", answers[2]],
        ]);
      }
      await respond(answers[2], joined);
      go();
      script.finish(run, { reply: "Done." });
      for (const session of [first, joined]) {
        await until(() => session.chat.status === "ready");
        assert.equal(textOf(session.chat.lastMessage), "Step 1. Step 2. Step 3. Done.");
        await assertAsSaved(session, chats);
      }
    });
  });
