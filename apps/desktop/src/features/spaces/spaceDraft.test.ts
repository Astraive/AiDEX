import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { Space } from "@aidex/client/dto/spaces";
import { changesBetween, draftOf, EMPTY_DRAFT, formOf, isChanged, problemsOf, rebase } from "./spaceDraft";

const space: Space = {
  id: "spc_1",
  name: "Launch",
  icon: "sparkles",
  color: "chart-2",
  created_at: 1,
  updated_at: 1,
  revision: 3,
  conversations: 0,
  instructions: "Be brief.",
  defaults: { mode: "plan", provider_id: "anthropic", model_id: "claude-sonnet", runtime_id: null },
  workspace_ids: ["wsp_1", "wsp_2"],
  memory_mode: "shared",
  delete_fingerprint: "none",
};

describe("the settings of a space in the form", () => {
  it("saves only what the user changed", () => {
    const draft = draftOf(space);
    assert.equal(isChanged(space, draft), false);
    assert.deepEqual(changesBetween(draft, draft), {});
    assert.deepEqual(changesBetween(draft, { ...draft, name: " Launch day " }), { name: "Launch day" });
    assert.deepEqual(changesBetween(draft, { ...draft, projects: ["wsp_2"] }), { workspace_ids: ["wsp_2"] });
  });

  it("sends mode and model together, because AiDEX Core replaces both", () => {
    const draft = draftOf(space);
    const { defaults } = changesBetween(draft, { ...draft, mode: "agent" });
    assert.equal(defaults?.mode, "agent");
    assert.equal(defaults?.provider_id, "anthropic");
    assert.equal(defaults?.model_id, "claude-sonnet");
    // Back to the default model of the app: no model is sent, which clears it.
    assert.deepEqual(changesBetween(draft, { ...draft, modelKey: null }), { defaults: { mode: "plan" } });
  });

  it("creates a space from what was filled in and leaves the rest to AiDEX Core", () => {
    assert.deepEqual(changesBetween(EMPTY_DRAFT, { ...EMPTY_DRAFT, name: "Garden", color: "chart-3" }), {
      name: "Garden",
      color: "chart-3",
    });
  });

  it("keeps the user's changes on top of what another window saved", () => {
    const draft = { ...draftOf(space), instructions: "Use tables." };
    const latest: Space = { ...space, revision: 4, name: "Launch day", instructions: "Be kind.", workspace_ids: [] };
    const rebased = rebase(space, draft, latest);
    assert.equal(rebased.name, "Launch day");
    assert.deepEqual(rebased.projects, []);
    assert.equal(rebased.instructions, "Use tables.");
    assert.deepEqual(changesBetween(draftOf(latest), rebased), { instructions: "Use tables." });
  });

  it("keeps what was typed while the space is read again, and follows the space otherwise", () => {
    const later: Space = { ...space, revision: 4, name: "Launch day" };
    const untouched = { base: space, draft: draftOf(space) };
    assert.deepEqual(formOf(space, undefined), untouched);
    assert.deepEqual(formOf(later, untouched), { base: later, draft: draftOf(later) });
    const typed = { base: space, draft: { ...draftOf(space), instructions: "Use tables." } };
    assert.equal(formOf(later, typed), typed);
    // Just saved, and the page has not read the space again.
    const saved = { base: later, draft: draftOf(later) };
    assert.equal(formOf(space, saved), saved);
  });

  it("says what keeps it from being saved, with characters counted as AiDEX Core does", () => {
    const named = { ...EMPTY_DRAFT, name: "Garden" };
    assert.deepEqual(problemsOf(named), {});
    assert.deepEqual(Object.keys(problemsOf({ ...named, name: "   " })), ["name"]);
    // One character each for the reader, two units each in JavaScript.
    assert.deepEqual(problemsOf({ ...named, name: "\u{1F331}".repeat(64) }), {});
    assert.deepEqual(Object.keys(problemsOf({ ...named, name: "\u{1F331}".repeat(65) })), ["name"]);
    assert.deepEqual(problemsOf({ ...named, instructions: "x".repeat(8000) }), {});
    assert.deepEqual(Object.keys(problemsOf({ ...named, instructions: "x".repeat(8001) })), ["instructions"]);
    assert.deepEqual(Object.keys(problemsOf({ ...named, projects: Array.from({ length: 33 }, String) })), ["projects"]);
  });
});
