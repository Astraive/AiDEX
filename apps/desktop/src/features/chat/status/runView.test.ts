import assert from "node:assert/strict";
import { test } from "node:test";
import type { AidexMessage, Conversation } from "@aidex/client/chat";
import type { Approval, Run, RunStatus } from "@aidex/client/dto/sessions";
import { latestRun, pendingApprovals, runView, type RunFacts } from "./runView";

const run = (status: RunStatus, changes: Partial<Run> = {}): Run =>
  ({ id: "run_1", parent_run_id: null, status, created_at: 1, updated_at: 1, ...changes }) as Run;
const thread = (runs: Run[], approvals: Partial<Approval>[] = []) => ({ runs, approvals }) as unknown as Conversation;
const answer = (metadata: AidexMessage["metadata"]): AidexMessage[] => [{ id: "a", role: "assistant", parts: [], metadata }];
const view = (facts: Partial<RunFacts>) =>
  runView({ messages: [], conversation: undefined, status: "ready", isLost: false, ...facts });

test("working, stopped following, and a lost connection are three different things", () => {
  const active = thread([run("running")]);
  assert.equal(view({ conversation: active, status: "streaming" }).state, "working");
  assert.equal(view({ conversation: active, status: "ready" }).state, "away");
  assert.equal(view({ conversation: active, status: "error", isLost: true }).state, "lost");
  assert.equal(view({ conversation: thread([run("completed")]) }).state, "idle");
  // The connection can also be lost while nothing works.
  assert.deepEqual(view({ conversation: thread([run("completed")]), isLost: true }), { state: "lost" });
  assert.equal(view({ status: "submitted" }).state, "sending");
});

test("it waits for requests and for questions, and counts both", () => {
  const conversation = thread([run("waiting_approval")], [{ id: "ap1", run_id: "run_1", status: "pending" }]);
  const live = { questions: [{ request_id: "q1", status: "asked" as const, questions: [] }] };
  const both = view({ conversation, messages: answer({ run: run("waiting_approval"), live }), status: "streaming" });
  assert.deepEqual([both.state, "waiting" in both && both.waiting], ["waiting", 2]);
  // A question does not change the status of its run.
  assert.equal(view({ messages: answer({ run: run("running"), live }), status: "streaming" }).state, "waiting");
});

test("the newer of what is shown and what was read says how the run is", () => {
  const conversation = thread([run("running", { updated_at: 5 }), run("running", { id: "run_CHILD", parent_run_id: "run_1", created_at: 9 })]);
  const shown = answer({ run: run("completed", { updated_at: 9 }) });
  assert.equal(latestRun({ messages: shown, conversation })?.status, "completed");
  assert.equal(latestRun({ messages: answer({ run: run("pending") }), conversation })?.status, "running");
  assert.equal(latestRun({ messages: shown, conversation: undefined })?.status, "completed");
});

test("a run that is over takes its open requests with it", () => {
  const approvals: Partial<Approval>[] = [
    { id: "dead", run_id: "run_1", status: "pending" },
    { id: "child", run_id: "run_2", status: "pending" },
    { id: "done", run_id: "run_2", status: "approved" },
  ];
  const conversation = thread([run("interrupted"), run("waiting_approval", { id: "run_2" })], approvals);
  assert.deepEqual(pendingApprovals(conversation).map(({ id }) => id), ["child"]);
});
