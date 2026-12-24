import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { EventEnvelope } from "../dto/daemon";
import type { Approval, Message, Run } from "../dto/sessions";
import { approval, call, conversation, message, run } from "../testing/desktop/nativeView";
import { approvalOf, toolDetails, type AidexMessage } from "./messages";
import { outline, textOf, toolsOf } from "./openChats";
import { RunModel } from "./runModel";

/**
 * A run, its events, and what is saved of it each time it is read. `isNew`: it was only just started,
 * and nothing of it was missed.
 */
function started(runtime_id: string | null = null, isNew = true) {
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
  const model = new RunModel(running, isNew);
  const read = (messages: Message[], approvals: Approval[] = [], others: Run[] = []) => {
    const status = approvals.some((one) => one.status === "pending") ? "waiting_approval" : "running";
    const runs = [{ ...running, status } as const, ...others];
    model.save(conversation("session_1", config, 0, { messages, runs, approvals }), messages);
  };
  const tell = (type: string, data: Record<string, unknown>) =>
    model.apply({ version: 2, cursor: 1, scope: {}, occurred_at: "", event: { type, data } } as EventEnvelope);
  const answer = () => ({ id: "run_1", role: "assistant", parts: model.parts }) as AidexMessage;
  /** The calls shown, each with what it says it does and the request made for it. */
  const shown = () =>
    toolsOf(answer()).map((part) => [part.toolCallId, part.state, part.input, approvalOf(part)?.id]);
  /** What the events of each call said about it. */
  const progress = () => toolsOf(answer()).map((part) => toolDetails(part).progress);
  if (isNew) read([]);
  return { read, tell, answer, shown, progress, interrupt: () => model.interrupt() };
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

describe("calls that are saved with one id", () => {
  const FIRST = "call_0";
  const of = (event: string, stored_call_id = FIRST) => ({ call_id: event, stored_call_id });
  const requested = (event: string, stored?: string) => ({
    ...of(event, stored),
    tool_id: "shell.exec",
    summary: "",
    risk: "medium",
  });
  const completed = (event: string, duration_ms: number) => ({
    ...of(event),
    duration_ms,
    summary: "",
  });
  const made = (index: number, command: string, id = FIRST) =>
    message(index, "assistant", `${command}. `, { calls: [shell(id, command)] });
  const result = (index: number, text = "ok", id = FIRST) =>
    message(index, "tool", text, { answers: id });

  it("each show what their own events said", () => {
    const { read, tell, progress } = started();
    tell("tool.requested", requested("e1"));
    read([made(1, "build")]);
    tell("tool.started", of("e1"));
    tell("tool.completed", completed("e1", 11));
    const first = [made(1, "build"), result(2)];
    read(first);
    // An event comes before what it is about is read, and has to lead to a read.
    assert.deepEqual(tell("tool.requested", requested("e2")), { read: true });
    const e1 = { state: "completed", duration_ms: 11 };
    assert.deepEqual(progress(), [e1]);
    read([...first, made(3, "test")]);
    assert.deepEqual(progress(), [e1, { state: "requested" }]);
    // The read can be ahead of the events, too.
    read([...first, made(3, "test"), result(4), made(5, "clean")]);
    tell("tool.completed", completed("e2", 22));
    tell("tool.requested", requested("e3"));
    assert.deepEqual(progress(), [e1, { state: "completed", duration_ms: 22 }, { state: "requested" }]);
  });

  it("keep that when the run is given up before one of them began", () => {
    const { read, tell, progress } = started();
    tell("tool.completed", completed("e1", 11));
    const dropped = "Tool execution did not complete successfully. Inspect the workspace first.";
    read([made(1, "build"), result(2), made(3, "test"), result(4, dropped)]);
    assert.deepEqual(progress(), [{ state: "completed", duration_ms: 11 }, undefined]);
  });

  it("show only how the open one is doing when some events can be missing", () => {
    const { read, tell, progress } = started(null, false);
    const messages = [made(1, "build"), result(2), made(3, "test"), result(4), made(5, "clean")];
    read(messages);
    tell("tool.requested", requested("e3"));
    assert.deepEqual(progress(), [undefined, undefined, { state: "requested" }]);
    // It can be about the call before this one, and only be late.
    tell("tool.completed", completed("e3", 33));
    assert.deepEqual(progress(), [undefined, undefined, undefined]);
    read([...messages, result(6)]);
    assert.deepEqual(progress(), [undefined, undefined, undefined]);
  });

  it("say nothing of the done ones after a lost connection or with a child run", () => {
    const messages = [made(1, "build"), result(2), made(3, "test"), result(4)];
    const child = { ...run("run_2", { id: "session_1" } as never, "running", 1), parent_run_id: "run_1" };
    for (const isLost of [true, false]) {
      const { read, tell, progress, interrupt } = started();
      if (isLost) interrupt();
      else read([], [], [child]);
      // Either the end of the second call was not heard, or this is what the child did.
      tell("tool.completed", completed("e1", 11));
      read(messages, [], isLost ? [] : [child]);
      assert.deepEqual(progress(), [undefined, undefined]);
    }
  });

  it("are read when one more begins, though the one before it seems to be open", () => {
    const { read, tell } = started(null, false);
    read([made(1, "build")]);
    assert.deepEqual(tell("tool.completed", completed("e1", 11)), { read: true });
    read([made(1, "build")]);
    assert.deepEqual(tell("tool.requested", requested("e2")), { read: true });
  });

  it("do not count a call that is answered without an event", () => {
    const { read, tell, progress } = started();
    const quiet = message(1, "assistant", "", { calls: [call("call_0", "agent_result", {})] });
    tell("tool.requested", requested("e1"));
    tell("tool.completed", completed("e1", 11));
    read([quiet, result(2), made(3, "test"), result(4)]);
    assert.deepEqual(progress(), [undefined, { state: "completed", duration_ms: 11 }]);
  });

  it("do not make late output of the run look new", () => {
    const { read, tell, answer } = started(null, false);
    read([made(1, "build"), result(2), made(3, "test")]);
    // All of this was sent before the conversation was read, and comes after it.
    tell("tool.completed", completed("e1", 11));
    tell("agent.run_delta", { agent_id: "run_1", text: "test. " });
    assert.equal(textOf(answer()), "build. test. ");
    tell("tool.requested", requested("e2"));
    tell("tool.completed", completed("e2", 22));
    tell("agent.run_delta", { agent_id: "run_1", text: "test. " });
    assert.equal(textOf(answer()), "build. test. test. ");
  });

  it("do not make it look new when several of them come late", () => {
    const { read, tell, answer } = started(null, false);
    const messages = [made(1, "build"), result(2), made(3, "test"), result(4), made(5, "clean")];
    read(messages);
    for (const [event, text] of [["e1", "test. "], ["e2", "clean. "]]) {
      tell("tool.requested", requested(event));
      tell("tool.completed", completed(event, 1));
      tell("agent.run_delta", { agent_id: "run_1", text });
      read(messages);
      assert.equal(textOf(answer()), "build. test. clean. ");
    }
  });

  it("do not make it look new when the call an event is about was over by then", () => {
    const { read, tell, answer } = started();
    tell("tool.completed", completed("e1", 11));
    // The first text did not come as output, so the rest has no place until all is read.
    tell("agent.run_delta", { agent_id: "run_1", text: "test. " });
    read([made(1, "build"), result(2), made(3, "test"), result(4), made(5, "clean")]);
    tell("tool.requested", requested("e2"));
    tell("tool.completed", completed("e2", 22));
    tell("agent.run_delta", { agent_id: "run_1", text: "clean. " });
    assert.equal(textOf(answer()), "build. test. clean. ");
  });

  it("say nothing of what another call came to while one waits for a person", () => {
    const { read, tell, progress } = started();
    tell("tool.completed", completed("e1", 11));
    const messages = [made(1, "build"), result(2), made(3, "test")];
    // Its request was read before its events came.
    read(messages, [request("ap2", "test")]);
    const e1 = { state: "completed", duration_ms: 11 };
    assert.deepEqual(progress(), [e1, undefined]);
    tell("tool.requested", requested("e2"));
    assert.deepEqual(progress(), [e1, { state: "requested" }]);
    // The only call with its id did not run yet, so what ended is not that one.
    const joined = started(null, false);
    joined.read([made(1, "build")], [request("ap1", "build")]);
    joined.tell("tool.completed", completed("e1", 11));
    assert.deepEqual(joined.progress(), [undefined]);
  });

  it("each have their request, also when the same is asked twice", () => {
    for (const isNamed of [true, false]) {
      const { read, tell, shown } = started();
      const about = (approval_id: string) => ({
        approval_id,
        ...(isNamed ? { stored_call_id: FIRST } : {}),
      });
      tell("approval.created", about("ap1"));
      read([made(1, "test")], [request("ap1", "test")]);
      tell("approval.approved", about("ap1"));
      tell("approval.created", about("ap2"));
      const calls = [made(1, "test"), result(2), made(3, "test")];
      read(calls, [request("ap1", "test", "approved"), request("ap2", "test")]);
      assert.deepEqual(
        shown().map(([, state, , id]) => [state, id]),
        [
          ["output-available", "ap1"],
          ["approval-requested", "ap2"],
        ],
      );
    }
  });

  it("have the open request where the run waits, whatever was asked before", () => {
    const { read, shown } = started();
    const long = shell(FIRST, `long ${"x".repeat(2000)}`);
    const both = message(1, "assistant", "", { calls: [long, shell(FIRST, "test")] });
    // Nothing tells for certain which of the two calls this one was for.
    const before = { ...request("ap1", "long", "approved"), arguments_truncated: true };
    read([both], [before]);
    read([both, result(2)], [before, request("ap2", "test")]);
    assert.deepEqual(
      shown().map(([, state, , id]) => [state, id]),
      [
        ["output-available", "ap1"],
        ["approval-requested", "ap2"],
      ],
    );
  });

  it("have the request that goes with what came of them", () => {
    const gaveUp = "Tool interrupted or approval expired; no automatic retry.";
    const refused = "Tool execution denied by user.";
    const asked = (approvals: Approval[], results = [gaveUp, "ok"]) => {
      const { read, shown } = started();
      read(
        results.flatMap((text, at) => [made(2 * at + 1, "test"), result(2 * at + 2, text)]),
        approvals,
      );
      return shown().map(([, , , id]) => id);
    };
    // The run stopped before it asked for the first one.
    const approved = request("ap2", "test", "approved");
    assert.deepEqual(asked([approved]), [undefined, "ap2"]);
    const expired = request("ap1", "test", "expired");
    assert.deepEqual(asked([expired, approved]), ["ap1", "ap2"]);
    assert.deepEqual(asked([expired]), ["ap1", undefined]);
    assert.deepEqual(asked([expired], ["ok", gaveUp]), [undefined, "ap1"]);
    const denied = request("ap2", "test", "denied");
    assert.deepEqual(asked([denied], ["ok", refused]), [undefined, "ap2"]);
    assert.deepEqual(asked([approved], [refused, "ok"]), [undefined, "ap2"]);
  });

  it("have no request when another call can be the one it was made for", () => {
    const { read, shown } = started();
    // The view shows four calls of a message, and nothing but the results of the others.
    const calls = ["a", "b", "c", "d", "e"].map((command) => shell(FIRST, command));
    const long = message(7, "assistant", "", { calls: [shell(FIRST, "x".repeat(2000))] });
    const messages = [message(1, "assistant", "", { calls }), ...[2, 3, 4, 5, 6].map((at) => result(at))];
    read([...messages, long, result(8)], [request("ap1", "e", "approved")]);
    assert.deepEqual(shown().map(([, , , id]) => id), Array(6).fill(undefined));
    // The last one can also be known only by the request: it runs, and has no result yet.
    const begun = started();
    const first = shell(FIRST, "x".repeat(2000));
    const five = message(1, "assistant", "", { calls: [first, ...calls.slice(1)] });
    begun.read([five, ...messages.slice(1, 5)], [request("ap1", "e", "approved")]);
    assert.deepEqual(begun.shown().map(([, , , id]) => id), Array(4).fill(undefined));
  });

  it("are not mixed up when the view shows only some calls of a message", () => {
    for (const isNamed of [true, false]) {
      const { read, tell, shown } = started();
      const ids = ["call_0", "call_1", "call_2", "call_3", "call_4"];
      const about = {
        approval_id: "ap1",
        intent_id: "i1",
        ...(isNamed ? { stored_call_id: "call_4" } : {}),
      };
      const five = (index: number) => {
        const calls = ids.map((id) => shell(id, `echo ${index}`));
        return [
          message(index, "assistant", "", { calls }),
          ...ids.map((id, at) => result(index + 1 + at, "ok", id)),
        ];
      };
      const all = [...five(1), ...five(7)];
      const waiting = all.slice(0, -1);
      const tools = () => shown().map(([, state, , id]) => [state, id]);
      const done = ["output-available", undefined];
      // The fifth call of the first message was not asked for.
      tell("approval.created", about);
      read(waiting, [request("ap1", "echo 7")]);
      const others = Array<unknown>(9).fill(done);
      assert.deepEqual(tools(), [...others, ["approval-requested", "ap1"]]);
      // It runs, and what it comes to is not saved yet.
      tell("approval.approved", about);
      read(waiting, [request("ap1", "echo 7", "approved")]);
      assert.deepEqual(tools(), [...others, ["approval-responded", "ap1"]]);
      read(all, [request("ap1", "echo 7", "approved")]);
      assert.deepEqual(tools(), [...others, ["output-available", "ap1"]]);
    }
  });

  it("have no request when they were sent back before one was made", () => {
    const { read, tell, shown, progress } = started();
    const refused = JSON.stringify({ is_error: true, code: "invalid", effect: "not_started" });
    const messages = [made(1, "test"), result(2, refused), made(3, "test"), result(4)];
    tell("approval.approved", { approval_id: "ap1", scope: "once", stored_call_id: FIRST });
    tell("tool.completed", completed("e1", 11));
    read(messages, [request("ap1", "test", "approved")]);
    assert.deepEqual(
      shown().map(([, state, , id]) => [state, id]),
      [
        ["output-error", undefined],
        ["output-available", "ap1"],
      ],
    );
    assert.deepEqual(progress(), [undefined, { state: "completed", duration_ms: 11 }]);
    // What was sent back cannot be the one either when the arguments of the request are cut.
    const cut = started();
    const long = message(3, "assistant", "", { calls: [shell(FIRST, "x".repeat(2000))] });
    const asked = { ...request("ap1", "x", "approved"), arguments_truncated: true };
    cut.read([made(1, "test"), result(2, refused), long, result(4)], [asked]);
    assert.deepEqual(cut.shown().map(([, , , id]) => id), [undefined, "ap1"]);
  });

  it("are never shown with what another one asks for", () => {
    const { read, tell, shown } = started();
    const long = (name: string) => shell(FIRST, `${name} ${"x".repeat(2000)}`);
    const messages = [
      message(1, "assistant", "", { calls: [long("first")] }),
      result(2),
      message(3, "assistant", "", { calls: [long("second")] }),
    ];
    const { arguments: whole } = shell(FIRST, "first");
    // The next request was read before the events of its call came.
    tell("tool.detail", { ...of("e1"), part: "arguments", text: whole, truncated: false });
    tell("tool.completed", completed("e1", 11));
    read(messages, [{ ...request("ap2", "second"), arguments_truncated: true }]);
    const [, , input, id] = shown()[1];
    assert.equal(id, "ap2");
    assert.match(String(input), /"second x/);
    // A child run uses the same ids, and its events do not say that they are from it.
    const other = started();
    other.read([message(1, "assistant", "", { calls: [long("first")] })]);
    const { arguments: text } = shell(FIRST, "second");
    other.tell("tool.detail", { ...of("e1"), part: "arguments", text, truncated: false });
    assert.match(String(other.shown()[0][2]), /"first x/);
  });

  it("have a request of their own in another program, too", () => {
    const { read, tell, shown } = started("omp");
    const asks = (id: string) => ({ approval_id: id, intent_id: id, stored_call_id: FIRST });
    const bash = (id: string, status?: Approval["status"]) => ({
      ...request(id, "bun test", status),
      tool_name: "bash",
      runtime_id: "omp",
    });
    const tools = () => shown().map(([id, state, , asked]) => [id, state, asked]);
    const saved = [message(1, "assistant", "")];
    tell("tool.requested", { ...requested("e1"), tool_id: "bash" });
    tell("approval.created", asks("ap1"));
    tell("approval.approved", asks("ap1"));
    tell("tool.completed", completed("e1", 11));
    // The request can come before the call it is for.
    tell("approval.created", asks("ap2"));
    read(saved, [bash("ap1", "approved"), bash("ap2")]);
    const first = ["e1", "output-available", "ap1"];
    assert.deepEqual(tools(), [first, ["approval:ap2", "approval-requested", "ap2"]]);
    tell("tool.requested", { ...requested("e2"), tool_id: "bash" });
    assert.deepEqual(tools(), [first, ["e2", "approval-requested", "ap2"]]);
  });
});
