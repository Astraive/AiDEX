import assert from "node:assert/strict";
import { test } from "node:test";
import { AidexError } from "@aidex/client/errors";
import { asSentence, errorText } from "./errorText";

test("a message of AiDEX Core reads as a sentence, and one that already does stays as it is", () => {
  assert.equal(asSentence("conversation not found"), "Conversation not found.");
  assert.equal(asSentence(" locked: try again! "), "Locked: try again!");
  assert.equal(asSentence("The provider is overloaded. Try again in a minute."), "The provider is overloaded. Try again in a minute.");
  assert.equal(asSentence(""), "");
});

test("a name keeps its spelling at the start of a sentence", () => {
  assert.equal(asSentence("exFAT keeps no journal"), "exFAT keeps no journal.");
  assert.equal(asSentence("fs_patch failed"), "fs_patch failed.");
  assert.equal(asSentence("claude-sonnet is busy"), "claude-sonnet is busy.");
});

test("an error of any kind says why", () => {
  const error = new AidexError({ code: "internal", kind: "rpc", message: "database disk image is malformed" });
  assert.equal(errorText(error), "Database disk image is malformed.");
  assert.equal(errorText(new Error("closed")), "Closed.");
});
