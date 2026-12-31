import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { RuntimeAnswer } from "../../dto/runtimeSession";
import { open } from "./openHost";

const message = (session_id: string, content: string, command_id = content) => ({
  session_id,
  content,
  command_id,
});
async function onOmp() {
  const host = open();
  const { id } = await host.call("conversation.create", {
    provider_id: "runtime",
    model_id: "default",
    runtime_id: "omp",
    title: "On OMP",
    workspace_id: null,
    mode: "agent",
    permission_mode: "supervised",
  });
  await host.follow(id);
  return { ...host, id };
}

describe("the mock host's runtime sessions", () => {
  it("keeps what waits for the turn and gives it back at an interrupt", async () => {
    const { id, call, refusal, events } = await onOmp();
    const early = await refusal("runtime.session.steer", message(id, "early"));
    assert.deepEqual(early.data, { reason: "no_running_turn" });
    const run = await call("runtime.session.send", message(id, "begin"));
    await call("runtime.session.queue", message(id, "later"));
    await call("runtime.session.steer", message(id, "now"));
    await call("runtime.session.steer", message(id, "now"));
    const other = await refusal("runtime.session.steer", message(id, "other", "now"));
    assert.deepEqual(other.data, { reason: "conflict" });
    const { steering, queued, ...state } = await call("runtime.session.get", { session_id: id });
    assert.equal(state.run?.id, run.id);
    assert.deepEqual([steering, queued], [["now"], ["later"]]);
    assert.deepEqual(events.findLast(({ type }) => type === "agent.queue")?.data, {
      agent_id: run.id,
      steering,
      queued,
    });

    const late = { session_id: id, run_id: "run_earlier" };
    const refused = await refusal("runtime.session.interrupt", late);
    assert.deepEqual(refused.data, { reason: "no_running_turn" });
    const ended = await call("runtime.session.interrupt", { session_id: id, run_id: run.id });
    assert.equal(ended.run.status, "cancelled");
    assert.deepEqual(ended.messages, ["now", "later"]);
    const { queued: left } = await call("runtime.session.get", { session_id: id });
    assert.deepEqual(left, []);
  });

  it("takes no message until an emergency stop is lifted", async () => {
    const { id, call, refusal } = await onOmp();
    await call("runtime.session.send", message(id, "begin"));
    await call("emergency.stop", {});
    for (const method of [
      "runtime.session.steer",
      "runtime.session.queue",
      "runtime.session.send",
    ] as const) {
      const refused = await refusal(method, message(id, "later"));
      assert.equal(refused.kind, "policy_denied", method);
      assert.deepEqual(refused.data, { reason: "emergency_stop" });
    }
    await call("emergency.resume", undefined);
    await call("runtime.session.queue", message(id, "later"));
    const { queued } = await call("runtime.session.get", { session_id: id });
    assert.deepEqual(queued, ["later"]);
  });

  it("keeps a model and an effort with the conversation", async () => {
    const { id, call, refusal } = await onOmp();
    await call("runtime.session.set_effort", { session_id: id, effort: "high" });
    const state = await call("runtime.session.set_model", { session_id: id, model_id: "small" });
    assert.deepEqual([state.model_id, state.effort], ["small", "high"]);
    assert.equal((await call("conversation.get", { id })).model_id, "small");
    await call("runtime.session.send", message(id, "begin"));
    const unknown = { session_id: id, effort: "ultra" };
    assert.deepEqual((await refusal("runtime.session.set_effort", unknown)).data, {
      reason: "effort_unsupported",
    });
  });

  it("keeps a question open until an answer fits it", async () => {
    const { id, call, refusal, events, host } = await onOmp();
    const run = await call("runtime.session.send", message(id, "begin"));
    const colors = {
      id: "1",
      text: "Which color?",
      options: [{ label: "Red" }, { label: "Blue" }],
      multiple: false,
    };
    const request_id = host.chat.question(run.id, [colors]);
    const { questions, capabilities } = await call("runtime.session.get", { session_id: id });
    assert.equal(capabilities.questions, true);
    assert.deepEqual(questions, [{ request_id, questions: [colors] }]);

    const reply = (...answers: RuntimeAnswer[]) => ({
      session_id: id,
      request_id,
      reply: { type: "answers" as const, answers },
    });
    for (const unfit of [
      reply(),
      reply({ id: "2", selected: ["Red"] }),
      reply({ id: "1", selected: ["Green"] }),
      reply({ id: "1", selected: ["Red", "Blue"] }),
      reply({ id: "1", selected: [], text: " " }),
    ]) {
      const refused = await refusal("runtime.session.answer", unfit);
      assert.deepEqual(refused.data, { reason: "invalid_request" });
    }
    const answer = reply({ id: "1", selected: ["Blue"] });
    assert.equal((await call("runtime.session.answer", answer)).status, "running");
    assert.deepEqual(events.findLast(({ type }) => type === "agent.question")?.data, {
      agent_id: run.id,
      request_id,
      status: "answered",
      questions: [],
    });
    assert.deepEqual((await refusal("runtime.session.answer", answer)).data, {
      reason: "question_closed",
    });
  });

  it("ends the turn whose question is dismissed", async () => {
    const { id, call, events, host } = await onOmp();
    const run = await call("runtime.session.send", message(id, "begin"));
    const request_id = host.chat.question(run.id, "Which name?");
    const dismissed = { session_id: id, request_id, reply: { type: "cancelled" as const } };
    assert.equal((await call("runtime.session.answer", dismissed)).status, "cancelled");
    assert.deepEqual((await call("runtime.session.get", { session_id: id })).questions, []);
    const told = events.slice(-2).map(({ type, data }) => [type, data?.status]);
    assert.deepEqual(told, [
      ["agent.question", "cancelled"],
      ["task.cancelled", undefined],
    ]);
  });

  it("lists commands once the runtime has run", async () => {
    const { id, call } = await onOmp();
    const names = async () => {
      const { commands } = await call("runtime.session.commands", { session_id: id });
      return commands.map(({ name }) => name);
    };
    assert.deepEqual(await names(), []);
    await call("runtime.session.send", message(id, "/context"));
    assert.deepEqual(await names(), ["context", "compact"]);
  });

  it("shortens a conversation once the runtime has run", async () => {
    const { id, call, refusal, host } = await onOmp();
    const compact = { session_id: id, instructions: "the plan", command_id: "shorter" };
    const early = await refusal("runtime.session.compact", compact);
    assert.deepEqual(early.data, { reason: "unsupported" });
    const run = await call("runtime.session.send", message(id, "begin"));
    host.chat.finish(run.id);
    await call("runtime.session.compact", compact);
    const { messages } = await call("conversation.get", { id });
    assert.equal(messages.at(-1)?.content, "/compact the plan");
  });

  it("refuses a conversation AiDEX answers itself", async () => {
    const { call, refusal } = open();
    const [{ id }] = (await call("conversation.list")).sessions;
    const state = await call("runtime.session.get", { session_id: id });
    assert.equal(state.runtime_id, null);
    assert.equal(state.capabilities.live_session, false);
    const refused = await refusal("runtime.session.steer", message(id, "now"));
    assert.deepEqual(refused.data, { reason: "unsupported" });
  });
});
