import assert from "node:assert/strict";
import { test } from "node:test";
import type { AidexMessage, AidexPart, ToolDetails } from "@aidex/client/chat";
import type { Approval, Run } from "@aidex/client/dto/sessions";
import { transcriptItems, type TranscriptItem } from "./transcriptItems";

const run = (changes: Partial<Run> = {}): Run =>
  ({ id: "run_1", parent_run_id: null, status: "running", message_index: 0, error: null, ...changes }) as Run;
const request = (id: string, status: Approval["status"] = "pending"): Approval =>
  ({ id, run_id: "run_1", tool_name: "shell_exec", arguments: { command: "bun test" }, status }) as Approval;
const text = (value: string): AidexPart => ({ type: "text", text: value, state: "done" });
const tool = (toolCallId: string, toolName: string, more: { output?: string; approval?: Approval; details?: ToolDetails } = {}) =>
  ({
    type: "dynamic-tool",
    toolCallId,
    toolName,
    input: {},
    ...(more.output === undefined ? { state: "input-available" } : { state: "output-available", output: more.output }),
    ...(more.approval ? { state: "approval-requested", approval: { id: more.approval.id, descriptor: more.approval } } : {}),
    toolMetadata: more.details,
  }) as unknown as AidexPart;
const question: AidexMessage = { id: "message:0", role: "user", parts: [text("Fix it")] };
const answer = (parts: AidexPart[], metadata: AidexMessage["metadata"] = { run: run() }): AidexMessage => ({
  id: "run_1",
  role: "assistant",
  parts,
  metadata,
});
const kinds = (items: readonly TranscriptItem[]) => items.map(({ type }) => type);
const only = <T extends TranscriptItem["type"]>(items: readonly TranscriptItem[], type: T) =>
  items.filter((item): item is Extract<TranscriptItem, { type: T }> => item.type === type);

test("an answer has a row for each thing it did, and one for how it ended", () => {
  const parts = [
    { type: "reasoning", text: "Look first.", state: "done" } as AidexPart,
    tool("c1", "web_search", { output: "{}" }),
    tool("c2", "web_search", { output: "{}" }),
    tool("c3", "fs_read", { output: "{}" }),
    text("Fixed."),
  ];
  const items = transcriptItems({ messages: [question, answer(parts, { run: run({ status: "completed" }) })] });
  assert.deepEqual(kinds(items), ["user", "reasoning", "searches", "tool", "text", "end"]);
  assert.equal(only(items, "searches")[0].parts.length, 2);
  assert.deepEqual([only(items, "end")[0].text, only(items, "end")[0].isLatest], ["Fixed.", true]);
  // While it works, nothing says that it ended.
  assert.ok(!kinds(transcriptItems({ messages: [question, answer(parts)] })).includes("end"));
});

test("a request takes the place of its call, and later calls have not begun", () => {
  const parts = [tool("c1", "fs_read", { output: "{}" }), tool("c2", "shell_exec", { approval: request("ap1") }), tool("c3", "fs_write")];
  const items = transcriptItems({ messages: [question, answer(parts)], approvals: [request("ap1")] });
  assert.deepEqual(kinds(items), ["user", "tool", "approval", "tool"]);
  assert.deepEqual(only(items, "tool").map(({ phase }) => phase), ["active", "queued"]);
  assert.equal(only(items, "approval")[0].isLapsed, false);

  // An agent can also make calls side by side: one that runs is not waiting.
  const beside = [parts[1], tool("c3", "fs_write", { details: { progress: { state: "running" } } })];
  assert.equal(only(transcriptItems({ messages: [question, answer(beside)] }), "tool")[0].phase, "active");
});

test("nobody can answer a request of a run that is over, whatever its record says", () => {
  for (const status of ["pending", "expired"] as const) {
    const parts = [tool("c1", "shell_exec", { approval: request("ap1", status) })];
    const items = transcriptItems({ messages: [question, answer(parts, { run: run({ status: "interrupted" }) })] });
    assert.deepEqual(only(items, "approval").map(({ isLapsed }) => isLapsed), [true]);
  }
});

test("a request that belongs to no call shown has its own row, once", () => {
  const parts = [tool("c1", "shell_exec", { approval: request("ap1") })];
  const items = transcriptItems({
    messages: [question, answer(parts)],
    approvals: [request("ap1"), request("ap_CHILD"), request("ap_DONE", "approved")],
  });
  assert.deepEqual(only(items, "approval").map(({ approval }) => approval.id), ["ap1", "ap_CHILD"]);
  // The list knows a request before its call is shown: the same row then, not a new one.
  const early = transcriptItems({ messages: [question], approvals: [request("ap1")] });
  assert.equal(only(early, "approval")[0].key, only(items, "approval")[0].key);
});

test("calls are made in order: the first one that is open runs, and those after it have not begun", () => {
  const parts = [tool("c1", "fs_read", { output: "{}" }), tool("c2", "shell_exec"), tool("c3", "shell_exec"), tool("c4", "web_search")];
  const phases = (list: AidexPart[]) =>
    transcriptItems({ messages: [answer(list)] }).flatMap((item) => ("phase" in item ? [item.phase] : []));
  assert.deepEqual(phases(parts), ["active", "active", "queued", "queued"]);
  // An agent that makes calls side by side says of each that it asked for it.
  const beside = ["c1", "c2"].map((id) => tool(id, "fs_read", { details: { progress: { state: "requested" } } }));
  assert.deepEqual(phases(beside), ["active", "active"]);
  // Searches stay one row while they are made one after the other.
  const searches = (output?: string) => [tool("c1", "web_search", { output }), tool("c2", "web_search")];
  assert.deepEqual([phases(searches()), phases(searches("{}"))], [["active"], ["active"]]);
});

test("what a command prints shows at the command until its result is there", () => {
  const data = { process_id: "p1", text: "1 pass", truncated: false, call: "c1" };
  const output: AidexPart = { type: "data-process", id: "p1", data };
  const running = transcriptItems({ messages: [answer([tool("c1", "shell_exec"), output])] });
  assert.deepEqual(kinds(running), ["tool"]);
  assert.equal(only(running, "tool")[0].live?.text, "1 pass");
  const done = transcriptItems({ messages: [answer([tool("c1", "shell_exec", { output: "{}" }), output])] });
  assert.deepEqual(kinds(done), ["tool"]);
  assert.equal(only(done, "tool")[0].live, undefined);
  // The command that waits for it did not print it, though it comes later.
  const [first, second] = only(transcriptItems({ messages: [answer([tool("c1", "shell_exec"), tool("c2", "shell_exec"), output])] }), "tool");
  assert.deepEqual([first.live?.text, second.live], ["1 pass", undefined]);
  // It belongs to no other tool.
  assert.deepEqual(kinds(transcriptItems({ messages: [answer([tool("c1", "fs_read"), output])] })), ["tool", "process"]);
});

test("questions show only while the run can hear the answer", () => {
  const live = { questions: [{ request_id: "q1", status: "asked" as const, questions: [] }] };
  assert.deepEqual(kinds(transcriptItems({ messages: [answer([], { run: run(), live })] })), ["question"]);
  assert.deepEqual(kinds(transcriptItems({ messages: [answer([], { run: run({ status: "failed" }), live })] })), ["end"]);
});

test("rows that say the same stay the same objects while the answer goes on", () => {
  const start = [question, answer([text("First."), tool("c1", "fs_read")])];
  const before = transcriptItems({ messages: start });
  assert.equal(transcriptItems({ messages: structuredClone(start) }, before), before);
  const after = transcriptItems({ messages: [question, answer([text("First."), tool("c1", "fs_read", { output: "{}" })])] }, before);
  assert.deepEqual(after.map((item, index) => item === before[index]), [true, true, false]);
});

test("dividers stand before the message they are about, and one for older messages waits for those", () => {
  const divider = (key: string, index: number) => ({ key, index, kind: "mode" as const, label: key, details: [] });
  const second: AidexMessage = { id: "message:4", role: "user", parts: [text("And now?")] };
  const messages = [question, answer([text("Done.")], { run: run({ status: "completed" }) }), second];
  const all = { messages, dividers: [divider("late", 9), divider("mid", 4)] };
  assert.deepEqual(kinds(transcriptItems(all)), ["user", "text", "end", "divider", "user", "divider"]);
  const tail = transcriptItems({ messages: [second], dividers: [divider("mid", 2)] });
  assert.deepEqual(kinds(tail), ["user"]);
});
