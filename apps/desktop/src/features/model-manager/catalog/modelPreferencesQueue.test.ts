import assert from "node:assert/strict";
import { test } from "node:test";
import type { ModelPreferences } from "@aidex/client/dto/preferences";
import {
  createModelPreferencesQueue,
  type PreferenceEdit,
} from "./modelPreferencesQueue";

const hide =
  (key: string): PreferenceEdit =>
  () => ({ list: "hidden_models", key, on: true });
const favorite =
  (key: string): PreferenceEdit =>
  () => ({ list: "favorite_models", key, on: true });
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

/** AiDEX Core whose answers the test releases one by one. */
function core(initial: Partial<ModelPreferences> = {}) {
  let stored: ModelPreferences = { favorite_models: [], hidden_models: [], ...initial };
  const saves: { patch: Partial<ModelPreferences>; answer: (failure?: Error) => Promise<unknown> }[] = [];
  const errors: string[] = [];
  let shown: ModelPreferences | undefined;
  let reads = 0;
  let readFailure: Error | undefined;
  const queue = createModelPreferencesQueue({
    read: async () => {
      reads += 1;
      if (readFailure) throw readFailure;
      return stored;
    },
    save: (patch) =>
      new Promise((resolve, reject) => {
        saves.push({
          patch,
          answer: (failure) => {
            if (failure) reject(failure);
            else {
              stored = { ...stored, ...patch };
              resolve(stored);
            }
            return settle();
          },
        });
      }),
    onChange: (lists) => {
      shown = lists;
    },
    onReadError: (caught) => errors.push(`read: ${(caught as Error).message}`),
    onSaveError: (caught) => errors.push(`save: ${(caught as Error).message}`),
  });
  return {
    queue,
    saves,
    errors,
    stored: () => stored,
    shown: () => shown,
    reads: () => reads,
    failReads: (failure: Error) => {
      readFailure = failure;
    },
  };
}

const known = (initial: Partial<ModelPreferences> = {}) => {
  const daemon = core(initial);
  daemon.queue.refreshed(daemon.stored());
  return daemon;
};

test("a change made between two replies keeps every earlier change", async () => {
  const daemon = known();
  daemon.queue.change(hide("a"));
  daemon.queue.change(hide("b"));
  assert.deepEqual(daemon.shown()?.hidden_models, ["a", "b"], "changes show at once");
  assert.equal(daemon.saves.length, 1, "one save at a time");
  await daemon.saves[0].answer();
  daemon.queue.change(hide("c"));
  assert.deepEqual(daemon.shown()?.hidden_models, ["a", "b", "c"]);
  while (daemon.saves.length < 3) await daemon.saves[daemon.saves.length - 1].answer();
  await daemon.saves[2].answer();
  assert.deepEqual(daemon.stored().hidden_models, ["a", "b", "c"]);
  assert.deepEqual(daemon.shown(), daemon.stored());
  assert.deepEqual(daemon.errors, []);
});

test("a failed save does not undo later ones", async () => {
  const daemon = known({ hidden_models: ["x"] });
  daemon.queue.change(hide("a"));
  daemon.queue.change(hide("b"));
  daemon.queue.change(favorite("f"));
  await daemon.saves[0].answer(new Error("refused"));
  assert.deepEqual(daemon.errors, ["save: refused"]);
  assert.equal(daemon.reads(), 1, "what is stored is read again");
  assert.deepEqual(daemon.saves[1].patch, { hidden_models: ["x", "b"], favorite_models: ["f"] });
  await daemon.saves[1].answer();
  assert.deepEqual(daemon.stored(), { hidden_models: ["x", "b"], favorite_models: ["f"] });
  assert.deepEqual(daemon.shown(), daemon.stored(), "the refused change is not shown");
});

test("a save sends only the lists it changes", async () => {
  const daemon = known({ favorite_models: ["f"] });
  daemon.queue.change(hide("a"));
  assert.deepEqual(daemon.saves[0].patch, { hidden_models: ["a"] });
});

test("changes made before the lists are known wait for one read", async () => {
  const daemon = core({ hidden_models: ["x"] });
  daemon.queue.change(hide("a"));
  daemon.queue.change(hide("b"));
  assert.equal(daemon.shown(), undefined);
  await settle();
  assert.equal(daemon.reads(), 1);
  assert.deepEqual(daemon.saves[0].patch, { hidden_models: ["x", "a", "b"] });
});

test("a failed first read saves nothing, and the next change reads again", async () => {
  const daemon = core();
  daemon.failReads(new Error("vault locked"));
  daemon.queue.change(hide("a"));
  await settle();
  assert.deepEqual(daemon.errors, ["read: vault locked"]);
  daemon.queue.change(hide("b"));
  await settle();
  assert.equal(daemon.reads(), 2);
  assert.equal(daemon.saves.length, 0);
});

test("a refresh during a save does not replace newer changes", async () => {
  const daemon = known();
  daemon.queue.change(hide("a"));
  daemon.queue.refreshed({ favorite_models: [], hidden_models: [] });
  assert.deepEqual(daemon.shown()?.hidden_models, ["a"]);
});

test("a closed queue ignores late answers but still reports a failed save", async () => {
  const daemon = known();
  daemon.queue.change(hide("a"));
  daemon.queue.change(hide("b"));
  const before = daemon.shown();
  daemon.queue.close();
  await daemon.saves[0].answer(new Error("vault locked"));
  assert.equal(daemon.saves.length, 1);
  assert.equal(daemon.shown(), before);
  assert.deepEqual(daemon.errors, ["save: vault locked"]);
});
