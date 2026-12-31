import { test } from "node:test";
import assert from "node:assert/strict";
import { AidexError, ErrorKind } from "@aidex/client/errors";
import type { RunStatus } from "@aidex/client/dto/sessions";
import { activeRun, latestStop, lockedByVault } from "./useSecurityStatus";

test("only pending, running, and waiting-for-approval runs count as active", () => {
  const statuses: Record<RunStatus, boolean> = {
    pending: true,
    running: true,
    waiting_approval: true,
    completed: false,
    failed: false,
    cancelled: false,
    interrupted: false,
  };
  for (const [status, active] of Object.entries(statuses)) assert.equal(activeRun({ status }), active, status);
  assert.equal(activeRun({ status: "unknown" }), false);
});

test("only a vault_locked failure counts as the locked state, not as a read error", () => {
  const failure = (kind: string) => new AidexError({ code: "permission_denied", kind, message: "refused" });
  assert.equal(lockedByVault(failure(ErrorKind.vaultLocked)), true);
  assert.equal(lockedByVault(failure(ErrorKind.daemonUnavailable)), false);
  assert.equal(lockedByVault(failure(ErrorKind.policyDenied)), false);
  assert.equal(lockedByVault(null), false);
  assert.equal(lockedByVault(undefined), false);
});

test("a read begun after a stop or a resume replaces what was known, an older one does not", () => {
  const stopped = { reason: "test", at: 100, report: { reason: "test" } as never };
  assert.equal(latestStop(stopped, { emergency_stop: undefined, began: 90 }), stopped);
  assert.deepEqual(latestStop(stopped, { emergency_stop: "test", began: 110 }), { reason: "test", report: stopped.report, at: 110 });
  assert.deepEqual(latestStop(stopped, { emergency_stop: undefined, began: 110 }), {
    reason: undefined,
    report: undefined,
    at: 110,
  });
});
