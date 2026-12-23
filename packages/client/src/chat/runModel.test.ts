import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { EventEnvelope } from "../dto/daemon";
import type { Approval, Message } from "../dto/sessions";
import { approval, call, conversation, message, run } from "../testing/desktop/nativeView";
import { approvalOf, type AidexMessage } from "./messages";
import { outline, toolsOf } from "./openChats";
import { RunModel } from "./runModel";

/** A run that was only just started, its events, and what is saved of it each time it is read. */
function started(runtime_id: string | null = null) {
  const config = {
    title: "Requests",
    workspace_id: "wsp_01FINAPP",
    mode: "agent",
    provider_id: "anthropic",
    model_id: "claude-sonnet",
    permission_mode: "supervised",
    runtime_id,
  } as const;
  const running = run("run_1", { id: "session_1", ...config }, "running", 1);
  const model = new RunModel(running, true);
  const read = (messages: Message[], approvals: Approval[] = []) => {
    const status = approvals.some((one) => one.status === "pending") ? "waiting_approval" : "running";
    const runs = [{ ...running, status } as const];
    model.save(conversation("session_1", config, 0, { messages, runs, approvals }), messages);
  };
  const tell = (type: string, data: Record<string, unknown>) =>
    model.apply({ version: 2, cursor: 1, scope: {}, occurred_at: "", event: { type, data } } as EventEnvelope);
  const answer = () => ({ id: "run_1", role: "assistant", parts: model.parts }) as AidexMessage;
  /** The calls shown, each with what it says it does and the request made for it. */
  const shown = () =>
    toolsOf(answer()).map((part) => [part.toolCallId, part.state, part.input, approvalOf(part)?.id]);
  read([]);
  return { read, tell, answer, shown };
}

const shell = (id: string, command: string) => call(id, "shell_exec", { command });
const request = (id: string, command: string, status: Approval["status"] = "pending"): Approval => ({
  ...approval(id, "run_1", "shell_exec", { command, timeout_ms: null }, null),
  status,
});

describe("a request for approval", () => {
  it("belongs to the call its event names", () => {
    const { read, tell, shown } = started();
    // The same command twice: nothing but the name tells the calls apart.
    const calls = [shell("t1", "bun test"), shell("t2", "bun test")];
    const saved = [message(1, "assistant", "Twice.", { calls })];
    const asked = (id: string) => ({ approval_id: "ap1", intent_id: "i1", stored_call_id: id });
    assert.deepEqual(tell("approval.created", asked("t2")), { read: true });
    read(saved, [request("ap1", "bun test")]);
    const input = { command: "bun test" };
    assert.deepEqual(shown(), [
      ["t1", "input-available", input, undefined],
      ["t2", "approval-requested", input, "ap1"],
    ]);
  });

  it("moves to the call its event names when it was read before the event came", () => {
    const { read, tell, shown } = started();
    const saved = [
      message(1, "assistant", "", { calls: [shell("t1", "bun test"), shell("t2", "bun test")] }),
    ];
    read(saved, [request("ap1", "bun test")]);
    assert.deepEqual(shown().map(([, , , id]) => id), ["ap1", undefined]);
    tell("approval.approved", { approval_id: "ap1", scope: "once", stored_call_id: "t2" });
    read(saved, [request("ap1", "bun test", "approved")]);
    assert.deepEqual(shown().map(([, , , id]) => id), [undefined, "ap1"]);
  });

  it("is never shown on a call that does something else", () => {
    for (const stored_call_id of ["t2", undefined, "t1"]) {
      const { read, tell, shown } = started();
      const calls = [shell("t1", "ls"), shell("t2", "bun run clean")];
      tell("approval.created", { approval_id: "ap1", intent_id: "i1", stored_call_id });
      read([message(1, "assistant", "", { calls })], [request("ap1", "bun run clean")]);
      const [listing, ...others] = shown();
      assert.deepEqual(listing, ["t1", "input-available", { command: "ls" }, undefined]);
      const asking = others.filter(([, state]) => state === "approval-requested");
      assert.equal(asking.length, 1);
      const [[id, , input, asked]] = asking;
      assert.equal(asked, "ap1");
      assert.equal((input as { command: string }).command, "bun run clean");
      // An event that names a call the request cannot be for leaves it on its own.
      assert.equal(id, stored_call_id === "t1" ? "approval:ap1" : "t2");
    }
  });

  it("does not stay behind once the call it was made for is known", () => {
    const { read, tell, shown } = started();
    // A message shows four of its calls: this request is for the fifth.
    const calls = ["t1", "t2", "t3", "t4", "t5"].map((id) => shell(id, `echo ${id}`));
    const results = calls.map(({ id }, at) => message(2 + at, "tool", "ok", { answers: id }));
    const made = message(1, "assistant", "", { calls });
    tell("approval.created", { approval_id: "ap1", intent_id: "i1", stored_call_id: "t5" });
    read([made, ...results.slice(0, 4)], [request("ap1", "echo t5")]);
    assert.deepEqual(shown().at(-1)?.slice(0, 2), ["approval:ap1", "approval-requested"]);
    tell("approval.approved", { approval_id: "ap1", scope: "once", stored_call_id: "t5" });
    read([made, ...results], [request("ap1", "echo t5", "approved")]);
    assert.deepEqual(
      shown().map(([id, , , asked]) => [id, asked]),
      [...["t1", "t2", "t3", "t4"].map((id) => [id, undefined]), ["t5", "ap1"]],
    );
  });
});

describe("a request of another program", () => {
  const asked = { approval_id: "ap1", intent_id: "i1", stored_call_id: "s1" };
  const call_id = "c1";
  const requested = { call_id, stored_call_id: "s1", tool_id: "bash", summary: "", risk: "medium" };
  const pending = { ...request("ap1", "bun test"), tool_name: "bash", runtime_id: "omp" };

  it("is shown on the call it was made for, up to the end of that call", () => {
    const { read, tell, answer, shown } = started("omp");
    const input = { command: "bun test", timeout_ms: null };
    const saved = [message(1, "assistant", "")];
    tell("tool.requested", requested);
    tell("approval.created", asked);
    read(saved, [pending]);
    // The program did not say what it calls the tool with, but the request does.
    assert.deepEqual(shown(), [["c1", "approval-requested", input, "ap1"]]);

    tell("approval.approved", { approval_id: "ap1", scope: "once", stored_call_id: "s1" });
    read(saved, [{ ...pending, status: "approved" }]);
    assert.deepEqual(shown(), [["c1", "approval-responded", input, "ap1"]]);
    tell("tool.started", { call_id, stored_call_id: "s1" });
    tell("tool.completed", { call_id, stored_call_id: "s1", duration_ms: 5, summary: "" });
    assert.deepEqual(shown(), [["c1", "output-available", input, "ap1"]]);
    assert.deepEqual(outline(answer()), ["bash: output-available"]);
  });

  it("joins its call when that is heard of later", () => {
    const { read, tell, shown } = started("omp");
    tell("approval.created", asked);
    read([message(1, "assistant", "")], [pending]);
    assert.deepEqual(shown().map(([id, state]) => [id, state]), [["approval:ap1", "approval-requested"]]);
    tell("tool.requested", requested);
    assert.deepEqual(shown().map(([id, state]) => [id, state]), [["c1", "approval-requested"]]);
  });

  it("is never shown on a call that does something else, whenever that is known", () => {
    const wipe = { ...request("ap1", "rm -rf build"), tool_name: "bash", runtime_id: "omp" };
    const says = (args: unknown) => ({
      call_id,
      stored_call_id: "s1",
      part: "arguments",
      text: JSON.stringify(args),
      truncated: false,
    });
    const reading: [string, unknown] = ["read", { path: "README.md" }];
    const others: [string, unknown][] = [
      reading,
      ["bash", { command: "ls" }],
      // The daemon passes on no more than a hash of the name.
      [`tool_${"0".repeat(32)}`, { path: "README.md" }],
    ];
    for (const [tool_id, args] of others)
      for (const isLate of [false, true]) {
        const { read, tell, answer, shown } = started("omp");
        const made = message(1, "assistant", "");
        tell("tool.requested", { ...requested, tool_id });
        if (!isLate) tell("tool.detail", says(args));
        tell("approval.created", asked);
        read([made], [wipe]);
        if (isLate) tell("tool.detail", says(args));
        const own = ["approval:ap1", "approval-requested", wipe.arguments, "ap1"];
        assert.deepEqual(shown(), [["c1", "input-available", args, undefined], own]);
        assert.equal(toolsOf(answer())[1].toolName, "bash");

        // Nor does what the call came to look like what came of the request.
        tell("approval.denied", { ...asked, reason: null });
        read([made], [{ ...wipe, status: "denied" }]);
        tell("tool.completed", { ...requested, duration_ms: 5 });
        assert.deepEqual(outline(answer()).at(-1), "bash: approval-responded");
        assert.deepEqual(shown()[0], ["c1", "output-available", args, undefined]);
      }

    // Without its arguments the name of the tool still tells.
    const { read, tell, shown } = started("omp");
    tell("tool.requested", { ...requested, tool_id: reading[0] });
    tell("approval.created", asked);
    read([message(1, "assistant", "")], [wipe]);
    assert.deepEqual(shown().map(([id, , , asking]) => [id, asking]), [["c1", undefined], ["approval:ap1", "ap1"]]);
  });

  it("shows what is approved, not what the call said of it", () => {
    for (const [text, truncated] of [['{"command":"bun', true], ['{"command":"bun test"}', false]]) {
      const { read, tell, shown } = started("omp");
      const detail = { call_id, stored_call_id: "s1", part: "arguments", text, truncated };
      tell("tool.requested", requested);
      tell("tool.detail", detail);
      tell("approval.created", asked);
      read([message(1, "assistant", "")], [pending]);
      assert.deepEqual(shown(), [["c1", "approval-requested", pending.arguments, "ap1"]]);
    }
  });

  it("stands on its own when nothing names its call", () => {
    const { read, tell, shown } = started("omp");
    tell("tool.requested", { ...requested, stored_call_id: undefined });
    tell("approval.created", { ...asked, stored_call_id: undefined });
    read([message(1, "assistant", "")], [pending]);
    assert.deepEqual(
      shown().map(([id, state]) => [id, state]),
      [
        ["c1", "input-available"],
        ["approval:ap1", "approval-requested"],
      ],
    );
  });
});
