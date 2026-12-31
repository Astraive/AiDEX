import assert from "node:assert/strict";
import { test } from "node:test";
import { hasUsableModel, keyHeadline, keyProblems, readiness } from "./readiness";

const problems = keyProblems(
  [
    { provider_id: "anthropic", kind: "credential_unavailable", message: "no key" },
    { provider_id: "openrouter", kind: "unauthorized", message: "401" },
    { provider_id: "ollama", kind: "unavailable", message: "down" },
  ],
  (id) => id.toUpperCase(),
);

test("only key failures are key problems", () => {
  assert.deepEqual(
    problems.map(({ providerId, missing }) => [providerId, missing]),
    [
      ["anthropic", true],
      ["openrouter", false],
    ],
  );
  assert.equal(keyHeadline(problems[0]), "The API key for ANTHROPIC is missing");
  assert.equal(keyHeadline(problems[1]), "OPENROUTER did not accept the API key");
});

test("models of a provider without its key do not count", () => {
  assert.equal(hasUsableModel({ modelProviders: ["anthropic"], problems, signedInAgent: false }), false);
  assert.equal(hasUsableModel({ modelProviders: ["anthropic", "openai"], problems, signedInAgent: false }), true);
  assert.equal(hasUsableModel({ modelProviders: [], problems, signedInAgent: true }), true);
  assert.equal(hasUsableModel({ modelProviders: [], problems: [], signedInAgent: false }), false);
});

const base = { loading: false, providerId: null, usable: false, problems: [] as typeof problems };

test("a chosen model whose key is missing is never ready", () => {
  const result = readiness({ ...base, state: "ready", providerId: "anthropic", usable: true, problems });
  assert.equal(result.kind, "key");
});

test("another provider's failure does not block a working choice", () => {
  assert.equal(readiness({ ...base, state: "ready", providerId: "openai", usable: true, problems }).kind, "ready");
});

test("without a usable model the reason is named", () => {
  assert.equal(readiness({ ...base, state: "none" }).kind, "none");
  assert.equal(readiness({ ...base, state: "none", problems }).kind, "key");
  assert.equal(readiness({ ...base, state: "none", usable: true }).kind, "choose");
  assert.equal(readiness({ ...base, state: "none", loading: true }).kind, "loading");
});
