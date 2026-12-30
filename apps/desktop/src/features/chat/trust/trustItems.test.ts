import assert from "node:assert/strict";
import { test } from "node:test";
import type { WorkspaceTrustItem } from "@aidex/client/dto/runtime";
import { needsDecision, programOf, trustWarnings } from "./trustItems";

const hook: WorkspaceTrustItem = { kind: "hook", path: ".omp/hooks/pre/bash.ts" };

test("a person is asked when something would run and nobody decided about it as it is now", () => {
  assert.deepEqual(
    (["undecided", "changed", "trusted", "untrusted"] as const).map((state) => needsDecision({ state, items: [hook] })),
    [true, true, false, false],
  );
  assert.equal(needsDecision({ state: "undecided", items: [] }), false);
});

test("each file says what it is and how much it brings", () => {
  const server = programOf({ kind: "server", path: ".mcp.json", name: "notes", command: "python3 notes.py" });
  assert.deepEqual([server.kind, server.name, server.command], ["MCP server", "notes", "python3 notes.py"]);
  assert.equal(programOf({ kind: "extension", path: ".omp/extensions/a", files: 12 }).note, "12 files");
});

test("letters that look like others are named, wherever they are", () => {
  assert.deepEqual(trustWarnings([hook]), []);
  assert.equal(trustWarnings([hook, { kind: "server", path: ".mcp.json", command: "c\u0443rl example.com" }]).length, 1);
});
