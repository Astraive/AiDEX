import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { Approval, ContentChunk } from "../../dto/sessions";
import { fileWrite } from "./largeRequests";
import { open } from "./openHost";

const answer = ({ id, fingerprint }: Approval, approved: boolean) => ({
  id,
  fingerprint,
  approved,
  command_id: `answer-${id}`,
});

/** The live drive, with what a run and its conversation look like between two steps. */
function openRun(session_id: string) {
  const opened = open();
  const { call, host } = opened;
  const session = () => call("conversation.get", { id: session_id });
  const pending = async () =>
    (await session()).approvals.filter(({ status }) => status === "pending");
  const run = async () => (await session()).runs[0];
  const types = () => opened.events.splice(0).map(({ type }) => type);
  return { ...opened, chat: host.chat, session, pending, run, types };
}

describe("a run that asks for approval", () => {
  it("parks on one request at a time, in every conversation", async () => {
    const { call } = open();
    const { sessions } = await call("conversation.list");
    for (const { id } of sessions) {
      const { runs, approvals } = await call("conversation.get", { id });
      for (const { id: run_id, status, pending_call_count } of runs) {
        const pending = approvals.filter(
          (approval) => approval.run_id === run_id && approval.status === "pending",
        );
        const waiting = status === "waiting_approval";
        assert.equal(pending.length, waiting ? 1 : 0, `${run_id} is ${status}`);
        assert.equal(pending_call_count > 0, waiting, `calls left for ${run_id}`);
      }
    }
  });

  it("asks for a call a test makes up, and returns its whole request in pages", async () => {
    const { chat, call, refusal, host } = openRun("session_CHAT");
    const { id } = await call("message.send", {
      session_id: "session_CHAT",
      content: "Go on.",
      command_id: "send-1",
    });
    const request = fileWrite(200 * 1024);
    const approval_id = chat.ask(id, request);
    assert.throws(() => chat.ask(id, request), /is waiting_approval/);

    const { approvals } = await call("approval.list", { run_id: id });
    assert.deepEqual(approvals.map((approval) => approval.id), [approval_id]);
    assert.equal(approvals[0].arguments_truncated, true);
    for (const [method, part] of [
      ["approval.arguments", request.arguments],
      ["approval.preview", request.preview],
    ] as const) {
      const pages: string[] = [];
      for (let offset: number | null = 0; offset !== null; ) {
        const page: ContentChunk = await call(method, { id: approval_id, offset });
        pages.push(page.content);
        offset = page.next_offset;
      }
      assert.ok(pages.length > 1);
      assert.deepEqual(JSON.parse(pages.join("")), part);
      assert.equal((await refusal(method, { id: "none" })).kind, "not_found");
    }
    host.lockVault();
    assert.equal((await refusal("approval.preview", { id: approval_id })).kind, "vault_locked");
  });

  it("brings its conversation back from wherever it was put", async () => {
    const { chat, call, session } = openRun("session_AGENT");
    const { id: run_id } = (await session()).runs[0];
    const shown = async () => {
      const { sessions } = await call("conversation.list", { archived: false, settled: false });
      return sessions.find(({ id }) => id === "session_AGENT")?.unread;
    };
    await call("conversation.archive", { id: "session_AGENT", command_id: "a" });
    assert.equal(await shown(), undefined);
    chat.question(run_id, "Which branch?");
    assert.equal(await shown(), true);
    await call("conversation.settle", { id: "session_AGENT", command_id: "s" });
    assert.equal(await shown(), undefined);
    chat.ask(run_id, { tool_name: "shell", arguments: { command: "ls" }, preview: null });
    assert.equal(await shown(), true);
  });

  it("runs after each answer, then asks for the next", async () => {
    const { chat, call, session, pending, run, follow, types } = openRun("session_APPROVAL");
    await follow("session_APPROVAL");
    const [edit] = await pending();
    assert.equal(edit.tool_name, "fs_patch");
    const answered = await call("approval.respond", answer(edit, true));
    assert.equal(answered.status, "running");
    assert.deepEqual(await pending(), []);
    assert.deepEqual(types(), ["approval.approved"]);

    chat.proceed("run_APPROVAL");
    const [newFile, ...others] = await pending();
    assert.deepEqual(others, []);
    assert.equal(newFile.tool_name, "fs_write");
    assert.equal((await run()).status, "waiting_approval");
    assert.equal((await run()).pending_call_count, 1);
    assert.deepEqual(types(), ["task.started", "approval.created"]);
    const saved = (await session()).messages.at(-1);
    assert.equal(saved?.tool_call_id, "p1");
    assert.match(saved?.content ?? "", /patched src\/server\.ts \(\+3 -1\)/);

    await call("approval.respond", answer(newFile, false));
    assert.equal((await session()).messages.at(-1)?.content, "Tool execution denied by user.");
    assert.equal((await run()).status, "running");
    chat.proceed("run_APPROVAL");
    assert.deepEqual(await pending(), []);
    assert.equal((await run()).status, "running");
    assert.deepEqual(types(), ["approval.denied", "task.started"]);
    chat.finish("run_APPROVAL", { reply: "The limiter is in place." });
    assert.equal((await run()).status, "completed");
    assert.deepEqual(
      (await call("approval.list", { run_id: "run_APPROVAL" })).approvals.map(({ status }) => status),
      ["approved", "denied"],
    );
  });

  it("fails when the approved command cannot run on this computer, and goes on without it", async () => {
    const failing = openRun("session_COMMAND");
    const [command] = await failing.pending();
    await failing.call("approval.respond", answer(command, true));
    failing.chat.proceed("run_COMMAND");
    assert.equal((await failing.run()).status, "failed");
    assert.match((await failing.run()).error ?? "", /cannot be enforced on this host/);

    const denied = openRun("session_COMMAND");
    await denied.call("approval.respond", answer(command, false));
    denied.chat.proceed("run_COMMAND");
    assert.equal((await denied.run()).status, "running");
  });

  it("refuses an answer to anything but the request that was shown", async () => {
    const { refusal, pending, run } = openRun("session_APPROVAL");
    const [approval] = await pending();
    const params = answer(approval, true);
    const wrong = await refusal("approval.respond", { ...params, fingerprint: "WRONG" });
    assert.deepEqual([wrong.kind, wrong.message], ["conflict", "approval fingerprint mismatch"]);
    const unnamed = await refusal("approval.respond", { ...params, command_id: "" });
    assert.equal(unnamed.message, "approval command id is required");
    assert.equal((await refusal("approval.respond", { ...params, id: "none" })).kind, "not_found");
    assert.equal((await run()).status, "waiting_approval");
    assert.deepEqual(await pending(), [approval]);
  });

  it("counts an answer once and keeps the first decision", async () => {
    const { call, refusal, pending, run, chat, follow, types } = openRun("session_APPROVAL");
    const [approval] = await pending();
    await follow("session_APPROVAL");
    await call("approval.respond", answer(approval, false));
    chat.proceed("run_APPROVAL");
    types();
    // The same answer once more changes nothing, not even the request that is open now.
    const repeated = await call("approval.respond", answer(approval, false));
    assert.deepEqual([repeated.status, repeated.pending_call_count], ["waiting_approval", 1]);
    const changed = await refusal("approval.respond", answer(approval, true));
    assert.equal(changed.message, "approval already decided differently");
    assert.equal((await pending()).length, 1);
    assert.equal((await run()).status, "waiting_approval");
    assert.deepEqual(types(), []);
  });

  it("gives up its request when it is stopped", async () => {
    const { call, refusal, session, pending } = openRun("session_APPROVAL");
    const [approval] = await pending();
    const stopped = await call("run.cancel", { id: "run_APPROVAL" });
    assert.deepEqual([stopped.status, stopped.pending_call_count], ["cancelled", 0]);
    const { approvals, messages } = await session();
    assert.deepEqual(
      approvals.map(({ status }) => status),
      ["expired"],
    );
    // Every call of the last answer has a result.
    assert.deepEqual(
      messages.slice(-2).map(({ tool_call_id }) => tool_call_id),
      ["p1", "p2"],
    );
    const late = await refusal("approval.respond", answer(approval, true));
    assert.equal(late.message, "approval already decided differently");
  });

  it("only does what a run in its state can do", async () => {
    const { chat, call, pending } = openRun("session_APPROVAL");
    assert.throws(() => chat.proceed("run_APPROVAL"), /is waiting_approval/);
    assert.throws(() => chat.stream("run_APPROVAL", "Hello"), /is waiting_approval/);
    await call("approval.respond", answer((await pending())[0], true));
    assert.throws(() => chat.finish("run_APPROVAL"), /2 calls left/);
    assert.throws(() => chat.finish("run_CHAT"), /is completed/);
  });
});

describe("the runs of a conversation", () => {
  it("stream and finish the answer to a message", async () => {
    const { chat, call, session, follow, types } = openRun("session_CHAT");
    const before = (await session()).total_messages;
    await follow("session_CHAT");
    const run = await call("message.send", {
      session_id: "session_CHAT",
      content: "Go on",
      command_id: "c1",
    });
    chat.stream(run.id, "Hel");
    chat.stream(run.id, "lo");
    chat.finish(run.id, { reply: "Hello" });
    assert.deepEqual(types(), [
      "task.started",
      "agent.delta",
      "agent.run_delta",
      "agent.delta",
      "agent.run_delta",
      "task.completed",
    ]);
    const after = await session();
    assert.equal(after.total_messages, before + 2);
    assert.equal(after.messages.at(-1)?.content, "Hello");
    assert.equal(after.runs.at(-1)?.status, "completed");
  });

  it("start one at a time, and once for each command", async () => {
    const { call, refusal, session } = openRun("session_CHAT");
    const message = { session_id: "session_CHAT", content: "Go on", command_id: "c1" };
    const busy = await refusal("agent.start", { ...message, session_id: "session_AGENT" });
    assert.equal(busy.message, "session already has an active root run");
    const first = await call("message.send", message);
    assert.equal((await call("message.send", message)).id, first.id);
    const reused = await refusal("message.send", { ...message, content: "Something else" });
    assert.equal(reused.message, "command id reused with different arguments");
    const second = await refusal("message.send", { ...message, command_id: "c2" });
    assert.equal(second.kind, "conflict");
    assert.equal((await refusal("message.send", { ...message, content: " " })).kind, "conflict");
    assert.equal((await session()).total_runs, 2);
  });

  it("stay as they ended, whoever stops them", async () => {
    const { call, run, follow, types } = openRun("session_CHAT");
    await follow("session_CHAT");
    const ended = await run();
    assert.deepEqual(await call("run.cancel", { id: "run_CHAT" }), ended);
    assert.deepEqual(await run(), ended);
    assert.deepEqual(types(), []);
  });

  it("take their task graph with them when they are stopped", async () => {
    const { call, session, follow, types } = openRun("session_AGENT");
    await follow("session_AGENT");
    assert.equal((await call("run.cancel", { id: "run_AGENT" })).status, "cancelled");
    assert.deepEqual(types(), ["task.cancelled"]);
    const [graph] = (await session()).task_graphs;
    assert.deepEqual(
      [graph.status, ...graph.nodes.map(({ status }) => status)],
      ["cancelled", "completed", "cancelled", "cancelled"],
    );
  });

  it("resume after an interruption, which expired what they asked for", async () => {
    const { chat, call, refusal, run, session } = openRun("session_APPROVAL");
    assert.equal((await refusal("run.resume", { id: "run_CHAT" })).kind, "conflict");
    chat.finish("run_APPROVAL", { status: "interrupted" });
    assert.equal((await session()).approvals[0].status, "expired");
    assert.equal((await call("run.resume", { id: "run_APPROVAL" })).status, "pending");
    assert.equal((await run()).status, "running");
  });

  it("neither start nor resume until an emergency stop is lifted", async () => {
    const { chat, call, refusal } = openRun("session_APPROVAL");
    chat.finish("run_APPROVAL", { status: "interrupted" });
    const message = { session_id: "session_CHAT", content: "Go on", command_id: "c1" };
    const first = await call("message.send", message);
    chat.finish(first.id);
    await call("emergency.stop", {});
    const next = { ...message, command_id: "c2" };
    for (const refused of [
      await refusal("message.send", next),
      await refusal("run.resume", { id: "run_APPROVAL" }),
    ]) {
      assert.equal(refused.kind, "policy_denied");
      assert.deepEqual(refused.data, { reason: "emergency_stop" });
    }
    assert.equal((await call("message.send", message)).id, first.id);
    await call("emergency.resume", undefined);
    assert.equal((await call("run.resume", { id: "run_APPROVAL" })).status, "pending");
    assert.equal((await call("message.send", next)).status, "running");
  });

  it("keep their conversation from being changed under them", async () => {
    const { call, refusal, session } = openRun("session_AGENT");
    const { checkpoints } = await session();
    const { id, after_digest: expected_digest } = checkpoints[0];
    const restore = { session_id: "session_AGENT", id, expected_digest };
    const configuration = { session_id: "session_AGENT", configuration: { title: "New" } };
    for (const { kind, message } of [
      await refusal("conversation.delete", { id: "session_AGENT" }),
      await refusal("agent.configuration.set", configuration),
      await refusal("checkpoint.restore", restore),
    ]) {
      assert.equal(kind, "conflict");
      assert.match(message, /^cancel active runs before /);
    }
    await call("run.cancel", { id: "run_AGENT" });
    const stale = await refusal("checkpoint.restore", { ...restore, expected_digest: "00" });
    assert.equal(stale.message, "checkpoint digest mismatch");
    assert.deepEqual(await call("checkpoint.restore", restore), { restored: id });
    assert.deepEqual(await call("conversation.delete", { id: "session_AGENT" }), { deleted: true });
  });
});
