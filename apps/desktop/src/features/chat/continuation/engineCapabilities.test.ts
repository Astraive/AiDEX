import { test } from "node:test";
import assert from "node:assert/strict";
import { shellNeedsFullAccessFrom } from "./engineCapabilities";

const confines = {
  shell_requires_full_access_on_windows: false,
  filesystem_confinement: true,
  network_confinement: true,
};

test("commands need Full access unless the computer confines their files and their network", () => {
  assert.equal(shellNeedsFullAccessFrom(confines), false);
  assert.equal(shellNeedsFullAccessFrom({ ...confines, filesystem_confinement: false }), true);
  assert.equal(shellNeedsFullAccessFrom({ ...confines, network_confinement: false }), true);
  assert.equal(shellNeedsFullAccessFrom({ ...confines, shell_requires_full_access_on_windows: true }), true);
});
