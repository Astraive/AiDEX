import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { settingsSections } from "../../app/features";
import { searchSettings, SETTING_ENTRIES } from "./search";

const found = (query: string) => searchSettings(query, settingsSections).map(({ section, title }) => `${section}: ${title}`);

describe("the settings search", () => {
  it("lists every section of the settings and no other", () => {
    assert.deepEqual(
      [...new Set(SETTING_ENTRIES.map(({ section }) => section))].sort(),
      settingsSections.map(({ id }) => id).sort(),
    );
  });

  it("finds a setting by its name and by another word for it", () => {
    assert.deepEqual(found("emergency"), ["security-overview: Emergency stop"]);
    assert.deepEqual(found("passphrase"), ["security-vault: Lock the vault"]);
    assert.ok(found("dark").includes("appearance: Theme"));
    assert.equal(found("oh my pi")[0], "agents: Oh My Pi");
  });

  it("puts a section named by the search first, once", () => {
    const matches = found("local models");
    assert.equal(matches[0], "local-models: Local models");
    assert.equal(matches.filter((match) => match === matches[0]).length, 1);
  });

  it("matches the start of words, and a plural", () => {
    assert.ok(found("omp").includes("agents: Oh My Pi"));
    for (const other of ["local-models: Compute and limits", "appearance: Density"])
      assert.ok(!found("omp").includes(other), other);
    assert.ok(found("sign in").includes("providers: Add provider"));
    assert.ok(!found("sign in").includes("updates: Integrity"));
    assert.ok(found("permissions").includes("security-sandbox: Default permission"));
    assert.equal(found("oh my p")[0], "agents: Oh My Pi");
    assert.ok(found("llama.cpp").includes("local-models: Import a model"));
  });

  it("finds what people call a setting", () => {
    assert.ok(found("dark mode").includes("appearance: Theme"));
    assert.ok(found("unlock").includes("security-vault: Lock the vault"));
    for (const query of ["policy", "policies"])
      for (const match of ["Sandbox and policies", "Default permission", "Sandbox protections"])
        assert.ok(found(query).includes(`security-sandbox: ${match}`), `${query}: ${match}`);
  });

  it("needs every word, and finds nothing for nothing", () => {
    assert.deepEqual(found("theme passphrase"), []);
    assert.deepEqual(found("   "), []);
  });
});
