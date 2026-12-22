import assert from "node:assert/strict";
import { test } from "node:test";
import { AidexError } from "@aidex/client/errors";
import { inferenceFailure } from "./inferenceFailure";

const failed = (kind: string) =>
  inferenceFailure(new AidexError({ code: "unavailable", kind, message: `${kind} happened` }));

test("an operation the bridge lost sight of may still be running", () => {
  for (const kind of ["io", "protocol"]) {
    const failure = failed(kind);
    assert.equal(failure.mayStillRun, true, kind);
    assert.match(failure.message, /may still be running/);
    assert.match(failure.message, new RegExp(`${kind} happened`));
  }
});

test("a refusal, a cancelled operation, and a stopped daemon are final", () => {
  for (const kind of ["conflict", "cancelled", "invalid_argument", "daemon_unavailable"])
    assert.deepEqual(failed(kind), { message: `${kind} happened`, mayStillRun: false });
});
