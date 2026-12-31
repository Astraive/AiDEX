import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { keyCommands } from "../../lib/shortcuts";
import { commands } from "../../app/features";
import type { Shell } from "../../layouts/shell";
import { matchGroups, parseQuery, type Group, type Entry } from "./search";

const group = (id: string, ...titles: (string | Entry)[]): Group<Entry> => ({
  id,
  label: id,
  entries: titles.map((title) => (typeof title === "string" ? { id: `${id}:${title}`, title } : title)),
});
const shown = (groups: Group<Entry>[]) => groups.map(({ id, entries }) => [id, entries.map(({ title }) => title)]);

describe("what was typed", () => {
  it("is narrowed to actions by a leading >", () => {
    assert.deepEqual(parseQuery("  > New "), { actionsOnly: true, needle: "new" });
    assert.deepEqual(parseQuery("a > b"), { actionsOnly: false, needle: "a > b" });
  });

  it("puts the group with the best answer first and leaves out what does not match", () => {
    const groups = [group("threads", "Renew the tokens", "Plan"), group("actions", "New thread"), group("projects", "lib")];
    assert.deepEqual(shown(matchGroups(groups, "new", 8)), [
      ["actions", ["New thread"]],
      ["threads", ["Renew the tokens"]],
    ]);
  });

  it("finds an entry by its other words, after the titles", () => {
    const groups = [group("settings", { id: "1", title: "Updates", words: "Settings General Updates" }, "General")];
    assert.deepEqual(shown(matchGroups(groups, "general", 8)), [["settings", ["General", "Updates"]]]);
  });

  it("lists the first of each while nothing is typed", () => {
    assert.deepEqual(shown(matchGroups([group("threads", "a", "b", "c"), group("spaces")], "", 2)), [
      ["threads", ["a", "b"]],
    ]);
  });
});

describe("the actions", () => {
  it("are all in the closed list of commands, under the same name", () => {
    for (const { id, label } of commands) assert.equal(keyCommands.find((command) => command.id === id)?.label, label, id);
  });

  it("only open something: none calls more than the shell", () => {
    for (const command of commands) {
      const calls: string[] = [];
      const shell = new Proxy({} as Shell, {
        get: (_, name) => () => calls.push(String(name)),
      });
      command.run(shell);
      assert.equal(calls.length, 1, command.id);
      assert.ok(["navigate", "startNewSession"].includes(calls[0]), command.id);
    }
  });
});
