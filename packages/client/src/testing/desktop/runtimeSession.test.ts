import assert from "node:assert/strict";
import { describe, it } from "node:test";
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

  it("keeps what a run asked until it is answered or the run ends", async () => {
    const { id, call, refusal, events, host } = await onOmp();
    const run = await call("runtime.session.send", message(id, "begin"));
    const [first, second] = ["Which branch?", "Which port?"].map((text) => host.chat.question(run.id, text));
    const open = async () => {
      const { questions } = await call("runtime.session.get", { session_id: id });
      return questions.map(({ request_id }) => request_id);
    };
    const told = () =>
      events.flatMap(({ type, data }) =>
        type === "agent.question" ? [[data?.request_id, data?.status]] : [],
      );
    assert.deepEqual(await open(), [first, second]);

    const reply = (...answers: { id: string; selected: string[]; text?: string }[]) => ({
      session_id: id,
      request_id: first,
      reply: { type: "answers" as const, answers },
    });
    const empty = await refusal("runtime.session.answer", reply({ id: "question_1", selected: [] }));
    assert.deepEqual(empty.data, { reason: "invalid_request" });
    const given = reply({ id: "question_1", selected: [], text: "main" });
    assert.equal((await call("runtime.session.answer", given)).id, run.id);
    assert.deepEqual((await refusal("runtime.session.answer", given)).data, { reason: "question_closed" });
    assert.deepEqual(await open(), [second]);
    host.chat.finish(run.id);
    assert.deepEqual(await open(), []);
    assert.deepEqual(told(), [
      [first, "asked"],
      [second, "asked"],
      [first, "answered"],
      [second, "cancelled"],
    ]);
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
