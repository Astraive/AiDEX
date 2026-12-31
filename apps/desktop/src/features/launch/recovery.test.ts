import assert from "node:assert/strict";
import { test } from "node:test";
import { confirmRecovery, isUnconfirmed, markUnconfirmed } from "./recovery";

const items = new Map<string, string>();
const store = {
  getItem: (key: string) => items.get(key) ?? null,
  setItem: (key: string, value: string) => void items.set(key, value),
  removeItem: (key: string) => void items.delete(key),
};

test("an unconfirmed key is remembered for its vault only, until it is confirmed", () => {
  markUnconfirmed(store, "vault_a");
  assert.equal(isUnconfirmed(store, "vault_a"), true);
  assert.equal(isUnconfirmed(store, "vault_b"), false);
  assert.equal(isUnconfirmed(store, undefined), false);
  assert.deepEqual([...items.values()], ["vault_a"], "only the vault's id is kept");
  confirmRecovery(store);
  assert.equal(isUnconfirmed(store, "vault_a"), false);
});
