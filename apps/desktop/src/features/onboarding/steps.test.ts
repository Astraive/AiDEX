import assert from "node:assert/strict";
import { test } from "node:test";
import { dismiss, isDismissed, reopen, skippedSteps, skipStep } from "./progress";
import { currentStep, stepLabel, type SetupFacts, type SkippableStepId } from "./steps";

const nothing: SetupFacts = { agent: false, model: false, project: false, hasThread: false };
const none = new Set<SkippableStepId>();

test("the first missing step is shown, in order", () => {
  assert.equal(currentStep(nothing, none), "agent");
  assert.equal(currentStep({ ...nothing, agent: true }, none), "model");
  assert.equal(currentStep({ ...nothing, agent: true, model: true }, none), "project");
  assert.equal(currentStep({ ...nothing, agent: true, model: true, project: true }, none), "thread");
});

test("a later step that is done already does not hide an earlier one that is not", () => {
  assert.equal(currentStep({ ...nothing, project: true }, none), "agent");
});

test("a skipped step is passed over, also while it cannot be read", () => {
  assert.equal(currentStep(nothing, new Set(["agent"])), "model");
  assert.equal(currentStep({ ...nothing, agent: undefined }, new Set(["agent", "model", "project"])), "thread");
});

test("nothing is decided before an earlier step is read", () => {
  assert.equal(currentStep({ ...nothing, agent: undefined }, none), "checking");
  assert.equal(currentStep({ ...nothing, agent: true, model: undefined }, none), "checking");
});

test("a drive with a thread and everything set up is finished", () => {
  assert.equal(currentStep({ agent: true, model: true, project: true, hasThread: true }, none), "finished");
});

test("steps are numbered across the launch screens and the guide", () => {
  assert.equal(stepLabel("passphrase"), "Step 2 of 6");
  assert.equal(stepLabel("thread"), "Step 6 of 6");
});

const memory = () => {
  const items = new Map<string, string>();
  return {
    getItem: (key: string) => items.get(key) ?? null,
    setItem: (key: string, value: string) => void items.set(key, value),
    removeItem: (key: string) => void items.delete(key),
  };
};

test("what was left for later is kept per drive, and reopening forgets it", () => {
  const store = memory();
  skipStep(store, "E:\\", "agent");
  skipStep(store, "E:\\", "project");
  dismiss(store, "E:\\");
  assert.deepEqual([...skippedSteps(store, "E:\\")], ["agent", "project"]);
  assert.equal(isDismissed(store, "E:\\"), true);
  assert.equal(isDismissed(store, "F:\\"), false);
  assert.deepEqual([...skippedSteps(store, "F:\\")], []);
  reopen(store, "E:\\");
  assert.equal(isDismissed(store, "E:\\"), false);
  assert.deepEqual([...skippedSteps(store, "E:\\")], []);
});

test("stored text that is not understood is ignored", () => {
  const store = memory();
  store.setItem("aidex.setup.skipped", "not json");
  assert.deepEqual([...skippedSteps(store, "E:\\")], []);
  skipStep(store, "E:\\", "model");
  assert.deepEqual([...skippedSteps(store, "E:\\")], ["model"]);
});
