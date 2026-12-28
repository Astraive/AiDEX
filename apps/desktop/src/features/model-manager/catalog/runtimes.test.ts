import { test } from "node:test";
import assert from "node:assert/strict";
import type { RuntimeConfig, RuntimeHealth } from "@aidex/client/dto/runtime";
import { runtimeSummary } from "../providers/providerItems";
import { runtimeHealthKind, runtimeInstalledText, runtimePickerStatus } from "./runtimes";

const health = (status: string): RuntimeHealth => ({
  id: "codex",
  installed: true,
  protocol_ready: false,
  authenticated: status === "authenticated_cached",
  status,
  limitations: [],
});

test("managed account statuses that runtime.health can return map onto known states", () => {
  assert.equal(runtimeHealthKind("ready"), "ready");
  assert.equal(runtimeHealthKind("binary_missing"), "binary_missing");
  assert.equal(runtimeHealthKind("integrity_failed"), "damaged");
  assert.equal(runtimeHealthKind("auth_required"), "auth_required");
  assert.equal(runtimeHealthKind("signed_out"), "auth_required");
  assert.equal(runtimeHealthKind("auth_pending"), "auth_pending");
  assert.equal(runtimeHealthKind("authenticated_cached"), "signed_in_unverified");
  assert.equal(runtimeHealthKind("installed_auth_unverified"), "auth_unverified");
  assert.equal(runtimeHealthKind("protocol_ready_auth_unverified"), "auth_unverified");
  assert.equal(runtimeHealthKind("something_new"), "unknown");
});

test("the picker never shows a raw status code", () => {
  for (const status of ["authenticated_cached", "auth_pending", "signed_out", "something_new"]) {
    const shown = runtimePickerStatus({ state: "ready", health: health(status) }, "Codex");
    assert.ok(!shown.statusText?.includes(status), `${status}: ${shown.statusText}`);
  }
  assert.deepEqual(runtimePickerStatus({ state: "ready", health: health("signed_out") }, "Codex"), {
    status: "setup",
  });
  assert.equal(runtimePickerStatus({ state: "ready", health: health("authenticated_cached") }, "Codex").status, "warning");
  assert.equal(runtimePickerStatus({ state: "ready", health: health("ready") }, "Codex").status, "ready");
});

test("a changed Oh My Pi says why it is not started and what to do", () => {
  const problem = "OMP was not started, because the file runtime/omp/omp is missing. Install AiDEX on this drive again.";
  const omp = { id: "omp", driver: "omp", executable: "bundle:omp", enabled: true } as RuntimeConfig;
  const shown = (reason: string | null) => {
    const state = { state: "ready", health: { ...health("integrity_failed"), problem: reason } } as const;
    return [runtimePickerStatus(state, "Oh My Pi"), runtimeSummary(omp, state, "Oh My Pi")];
  };
  assert.deepEqual(shown(problem), [
    { status: "error", statusText: problem },
    { headline: "Not started", detail: problem, tone: "danger" },
  ]);
  for (const text of shown(null)) assert.match(JSON.stringify(text), /Install AiDEX on this drive again/);
});

test("the Oh My Pi in AiDEX is checked, and not installed", () => {
  assert.equal(runtimeInstalledText("Oh My Pi", "bundle:omp"), "AiDEX comes with Oh My Pi, and it is intact.");
  assert.equal(runtimeInstalledText("Codex", "bin/codex"), "Installed and verified bin/codex.");
});
