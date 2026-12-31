import assert from "node:assert/strict";
import { test } from "node:test";
import type { RuntimeConfig, RuntimeHealth } from "@aidex/client/dto/runtime";
import {
  agentState,
  hasSignedInAgent,
  hasUsableModel,
  keyHeadline,
  keyProblems,
  readiness,
  unlistedHeadline,
  unlistedProviders,
} from "./readiness";

const failures = [
  { provider_id: "anthropic", kind: "credential_unavailable", message: "no key" },
  { provider_id: "openrouter", kind: "unauthorized", message: "401" },
  { provider_id: "ollama", kind: "unavailable", message: "down" },
] as const;
const nameOf = (id: string) => id.toUpperCase();
const problems = keyProblems(failures, nameOf);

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

test("other failures and empty listings name their provider", () => {
  const unlisted = unlistedProviders({
    failures: [...failures, { provider_id: "openai", kind: "offline_refused", message: "offline" }],
    configured: ["anthropic", "ollama", "openai", "custom", "local"],
    modelProviders: ["local"],
    nameOf,
  });
  assert.deepEqual(unlisted.map(unlistedHeadline), [
    "OLLAMA could not list its models",
    "AiDEX is offline, so OPENAI cannot list its models",
    "CUSTOM lists no chat models",
  ]);
});

test("models of a provider without its key do not count", () => {
  assert.equal(hasUsableModel({ modelProviders: ["anthropic"], problems, signedInAgent: false }), false);
  assert.equal(hasUsableModel({ modelProviders: ["anthropic", "openai"], problems, signedInAgent: false }), true);
  assert.equal(hasUsableModel({ modelProviders: [], problems, signedInAgent: true }), true);
  assert.equal(hasUsableModel({ modelProviders: [], problems: [], signedInAgent: false }), false);
});

const runtime = (enabled = true): RuntimeConfig => ({
  id: "omp",
  driver: "omp",
  executable: "bundle:omp",
  argv: [],
  profile: null,
  enabled,
  auth: { kind: "none" },
});
const health = (status: string, installed = true): RuntimeHealth => ({
  id: "omp",
  installed,
  protocol_ready: status === "protocol_ready_auth_unverified",
  authenticated: false,
  status,
  executable_source: "bundle",
  version: null,
  compatibility: null,
  tested_version: null,
  problem: null,
  limitations: [],
});
const checked = (status: string, installed = true) =>
  agentState([runtime()], { omp: { state: "ready", health: health(status, installed) } }).kind;

test("an installed agent is offered without being signed in", () => {
  assert.equal(checked("protocol_ready_auth_unverified"), "offered");
  assert.equal(checked("installed_auth_unverified"), "offered");
  assert.equal(checked("binary_missing", false), "down");
  assert.equal(checked("integrity_failed"), "down");
  assert.equal(checked("auth_required"), "down");
  assert.equal(agentState([runtime()], {}).kind, "pending");
  assert.equal(agentState([runtime(false)], {}).kind, "none");
});

const base = {
  loading: false,
  vault: null,
  providerId: null,
  usable: false,
  problems: [] as typeof problems,
  unlisted: [] as ReturnType<typeof unlistedProviders>,
  agent: { kind: "none" } as ReturnType<typeof agentState>,
  chosenAgent: null as ReturnType<typeof agentState> | null,
  readError: null,
};
const offline = { providerId: "anthropic", name: "Anthropic", reason: "offline" } as const;

test("a chosen model whose key is missing is never ready", () => {
  const result = readiness({ ...base, state: "ready", providerId: "anthropic", usable: true, problems });
  assert.equal(result.kind, "key");
});

test("another provider's failure does not block a working choice", () => {
  assert.equal(readiness({ ...base, state: "ready", providerId: "openai", usable: true, problems }).kind, "ready");
});

test("without a usable model the reason is named", () => {
  const kind = (input: Partial<Parameters<typeof readiness>[0]>) =>
    readiness({ ...base, state: "none", ...input }).kind;
  assert.equal(kind({}), "none");
  assert.equal(kind({ problems }), "key");
  assert.equal(kind({ usable: true }), "choose");
  assert.equal(kind({ agent: { kind: "offered" } }), "choose");
  assert.equal(kind({ agent: { kind: "pending" } }), "loading");
  assert.equal(kind({ agent: { kind: "down", name: "Codex" } }), "agent-down");
  assert.equal(kind({ unlisted: [offline] }), "unlisted");
  // The chosen provider's trouble is said even though another model could be picked.
  assert.equal(kind({ state: "unlisted", providerId: "anthropic", usable: true, unlisted: [offline] }), "unlisted");
  assert.equal(kind({ readError: "database disk image is malformed" }), "unread");
  assert.equal(kind({ loading: true }), "loading");
  assert.equal(kind({ vault: "missing", usable: true }), "vault");
});

test("a chosen agent that cannot run is never ready", () => {
  for (const [status, installed] of [["integrity_failed", true], ["binary_missing", false], ["auth_required", true]] as const) {
    const chosenAgent = agentState([runtime()], { omp: { state: "ready", health: health(status, installed) } });
    const result = readiness({ ...base, state: "ready", usable: true, chosenAgent });
    assert.deepEqual(result, { kind: "agent-down", name: "Oh My Pi" }, status);
  }
  assert.equal(readiness({ ...base, state: "ready", chosenAgent: { kind: "pending" } }).kind, "loading");
  assert.equal(readiness({ ...base, state: "ready", chosenAgent: { kind: "offered" } }).kind, "ready");
});

test("only an agent that is enabled and can run counts as signed in", () => {
  const signedIn = (enabled: boolean, status: string, installed = true) =>
    hasSignedInAgent([runtime(enabled)], {
      omp: { state: "ready", health: { ...health(status, installed), authenticated: true } },
    });
  assert.equal(signedIn(true, "ready"), true);
  assert.equal(signedIn(false, "ready"), false);
  assert.equal(signedIn(true, "binary_missing", false), false);
  assert.equal(signedIn(true, "integrity_failed"), false);
});
