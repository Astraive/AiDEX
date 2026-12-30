import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { runtimeEvents, runtimeEventsRun } from "../fixtures/runtimeEvents";
import { toolDetails, type AidexMessage } from "./messages";
import { openChats, outline, textOf, toolsOf, until } from "./openChats";

/** A conversation with a run of another program, which keeps its calls to itself, and its events. */
async function external(runtime_id: string | null = "omp") {
  const chats = openChats();
  const { id } = await chats.daemon.call("conversation.create", {
    title: "Live",
    workspace_id: "wsp_01FINAPP",
    mode: "agent",
    provider_id: "anthropic",
    model_id: "claude-sonnet",
    permission_mode: "supervised",
    runtime_id,
  });
  const session = chats.registry.open(id);
  await until(() => session.state.phase === "ready");
  const answered = session.send("Look around");
  await until(() => session.chat.lastMessage?.role === "assistant");
  const run = session.chat.lastMessage?.id as string;
  return {
    ...chats,
    session,
    answered,
    run,
    answer: () => session.chat.lastMessage as AidexMessage,
    /** An event about the run, or about one of its calls. */
    tell: (type: string, data: Record<string, unknown> = {}) =>
      chats.emit(id, { type, data: type.startsWith("agent.") ? { agent_id: run, ...data } : data }),
  };
}

/** Whether a call's output is what it printed so far, and it still runs. */
const isPreliminary = (part: ReturnType<typeof toolsOf>[number]): boolean =>
  part.state === "output-available" && part.preliminary === true;

describe("what a run says only while it works", () => {
  it("shows its reasoning where it came, apart from what it answered", async () => {
    const { session, script, tell, answer, answered, run } = await external();
    tell("agent.thinking_delta", { text: "Two tabs " });
    tell("agent.thinking_delta", { text: "race." });
    script.stream(run, "I'll check.");
    tell("agent.thinking_delta", { text: "Now the fix." });
    script.stream(run, " Found it.");
    await until(() => textOf(answer()) === "I'll check. Found it.");
    const parts = [
      "reasoning: Two tabs race.",
      "text: I'll check.",
      "reasoning: Now the fix.",
      "text:  Found it.",
    ];
    assert.deepEqual(outline(answer()), parts);
    script.finish(run, { reply: "I'll check. Found it." });
    await answered;
    assert.deepEqual(outline(answer()), parts);
    // Reading the conversation again does not take away what is not saved.
    await session.load();
    assert.deepEqual(outline(answer()), parts);
  });

  it("shows the calls of another program with what it said about them", async () => {
    const { script, tell, answer, answered, run } = await external();
    script.stream(run, "Looking.");
    const read = { call_id: "c1" };
    tell("tool.requested", { ...read, tool_id: "read", summary: "", risk: "low" });
    tell("tool.detail", { ...read, part: "arguments", text: '{"path":"a.ts"}', truncated: false });
    tell("tool.started", read);
    tell("tool.detail", { ...read, part: "output", text: "line 1\n", truncated: false });
    await until(() => toolsOf(answer())[0]?.state === "output-available");
    const [printing] = toolsOf(answer());
    assert.deepEqual([printing.toolName, printing.input], ["read", { path: "a.ts" }]);
    assert.deepEqual([printing.output, isPreliminary(printing)], ["line 1\n", true]);

    tell("tool.detail", { ...read, part: "output", text: "line 1\nline 2\n", truncated: false });
    tell("tool.detail", { ...read, part: "result", text: "2 lines of", truncated: true });
    tell("tool.completed", { ...read, duration_ms: 40, summary: "" });
    // It did not say which tool this was, and it came out of order.
    tell("tool.failed", { call_id: "c2", code: "failed", message: "tool failed" });
    tell("tool.started", { call_id: "c2" });
    tell("tool.requested", { call_id: "c3", tool_id: "bash", summary: "", risk: "high" });
    tell("tool.denied", { call_id: "c3", reason: "denied" });
    script.stream(run, " Done.");
    await until(() => textOf(answer()) === "Looking. Done.");
    assert.deepEqual(outline(answer()), [
      "text: Looking.",
      "read: output-available",
      "tool: output-error",
      "bash: output-denied",
      "text:  Done.",
    ]);
    const [done] = toolsOf(answer());
    assert.deepEqual([done.output, isPreliminary(done)], ["2 lines of", false]);
    assert.deepEqual(toolDetails(done), {
      progress: { state: "completed", duration_ms: 40 },
      output_truncated: true,
    });
    script.finish(run, { reply: "Looking. Done." });
    await answered;
    assert.equal(toolsOf(answer()).length, 3);
  });

  it("shows a turn as OMP reported it", async () => {
    const { script, tell, answer, answered, run } = await external();
    for (const event of runtimeEvents) {
      if (event.type === "task.started" || event.type === "task.completed") continue;
      const { agent_id, ...data } = { agent_id: "", ...event.data };
      if (agent_id) assert.equal(agent_id, runtimeEventsRun);
      tell(event.type, data);
    }
    await until(() => textOf(answer()) === "did rich");
    assert.equal(outline(answer())[0], "reasoning: First thought.\n\nSecond.");
    const [make, read] = toolsOf(answer());
    assert.deepEqual([make.state, make.input, make.output], [
      "output-available",
      { command: "make" },
      "one\ntwo\n\nexit 0",
    ]);
    assert.deepEqual([read.state, read.errorText], ["output-error", "File not found"]);
    const { usage, todos, subagents } = answer().metadata?.live ?? {};
    assert.equal(usage?.context_tokens, 1300);
    assert.deepEqual(todos?.[0].items.map(({ status }) => status), [
      "completed",
      "in_progress",
      "blocked",
    ]);
    assert.deepEqual(subagents?.map(({ name, status }) => [name, status]), [["explore", "cancelled"]]);
    script.finish(run, { reply: "did rich" });
    await answered;
  });

  it("holds the newest of each report the run makes about itself", async () => {
    const { script, tell, answer, answered, run } = await external();
    const live = () => answer().metadata?.live;
    const none = {
      input_tokens: null,
      output_tokens: null,
      cache_read_tokens: null,
      cache_write_tokens: null,
      cost_micro_usd: null,
      context_tokens: null,
      context_window: null,
    };
    tell("agent.usage", { usage: { input_tokens: 10, output_tokens: 2, context_tokens: 190_000 } });
    await until(() => live()?.usage);
    const first = { ...none, input_tokens: 10, output_tokens: 2, context_tokens: 190_000 };
    assert.deepEqual(live()?.usage, first);
    // Shown after the first, not together with it, and with nothing of it.
    tell("agent.usage", { usage: { input_tokens: 25, context_window: 200_000 } });
    await until(() => live()?.usage?.input_tokens === 25);
    const items = [{ text: "Find the race", status: "completed" }];
    tell("agent.todos", { phases: [] });
    tell("agent.todos", { phases: [{ name: "Fix", items }] });
    const helper = { subagent_id: "s1", name: "reviewer" };
    tell("agent.subagent", { ...helper, status: "running" });
    tell("agent.subagent", { subagent_id: "s2", name: "tester", status: "pending" });
    tell("agent.subagent", { ...helper, status: "completed", tokens: 90 });
    tell("agent.queue", { steering: ["and the docs"], queued: [] });
    const questions = [{ id: "q1", text: "Which one?", options: [], multiple: false }];
    tell("agent.question", { request_id: "r1", status: "asked", questions });
    tell("agent.question", { request_id: "r2", status: "asked", questions });
    tell("agent.question", { request_id: "r1", status: "answered", questions: [] });
    // Another run's reports are not this one's.
    tell("agent.usage", { agent_id: "run_CHILD", usage: { input_tokens: 1 } });
    await until(() => live()?.questions?.length === 1);
    assert.deepEqual(live(), {
      usage: { ...none, input_tokens: 25, context_window: 200_000 },
      todos: [{ name: "Fix", items }],
      subagents: [
        { ...helper, status: "completed", tokens: 90 },
        { subagent_id: "s2", name: "tester", status: "pending" },
      ],
      queue: { steering: ["and the docs"], queued: [] },
      questions: [{ request_id: "r2", status: "asked", questions }],
    });
    script.finish(run, { reply: "Done." });
    await answered;
    // Nothing waits for an answer once the run is over.
    assert.deepEqual([live()?.questions, live()?.queue], [[], { steering: [], queued: [] }]);
    assert.equal(live()?.usage?.input_tokens, 25);
  });

  it("puts notices and what its processes print next to the text they came with", async () => {
    const { script, tell, answer, answered, run } = await external();
    tell("process.output", { process_id: "p0", stream: "stdout", chunk: "somebody else's" });
    script.stream(run, "Run");
    tell("agent.notice", { level: "warning", message: "Low on credit", source: "omp" });
    script.stream(run, "ning.");
    tell("tool.started", { call_id: "c1" });
    tell("process.output", { process_id: "p1", stream: "stdout", chunk: "ok " });
    tell("process.output", { process_id: "p1", stream: "stderr", chunk: "x".repeat(70_000) });
    tell("model.fallback", { from: "a", to: "b", reason: "busy" });
    tell("agent.retry", { attempt: 2, reason: "timeout" });
    await until(() => answer().parts.some(({ type }) => type === "data-process"));
    // The notice does not cut the word in two.
    assert.deepEqual(outline(answer()), [
      "text: Running.",
      "data-notice",
      "tool: input-available",
      "data-process",
      "data-notice",
      "data-notice",
    ]);
    const printed = answer().parts.find((part) => part.type === "data-process");
    assert.ok(printed?.type === "data-process");
    assert.deepEqual([printed.data.text.length, printed.data.truncated], [64 * 1024, true]);
    const notices = answer().parts.flatMap((part) => (part.type === "data-notice" ? [part.data] : []));
    assert.deepEqual(notices, [
      { kind: "notice", level: "warning", message: "Low on credit", source: "omp" },
      { kind: "fallback", from: "a", to: "b", reason: "busy" },
      { kind: "retry", attempt: 2, reason: "timeout" },
    ]);
    script.finish(run, { reply: "Running." });
    await answered;
  });
});
