import assert from "node:assert/strict";
import { describe, test } from "node:test";
import { findTrigger, replaceTrigger, type ComposerTriggerCharacter } from "./trigger";

const ALL: readonly ComposerTriggerCharacter[] = ["/", "@", "$"];

/** The trigger at `|` in the text. */
function at(marked: string, characters = ALL) {
  const caret = marked.indexOf("|");
  return findTrigger(marked.replace("|", ""), caret, characters);
}

describe("what opens a menu", () => {
  test("a slash at the start of a line", () => {
    assert.deepEqual(at("/|"), { character: "/", query: "", start: 0, end: 1 });
    assert.deepEqual(at("first\n/pl|an"), { character: "/", query: "pl", start: 6, end: 9 });
  });

  test("an at sign or a dollar sign at the start of a word", () => {
    assert.deepEqual(at("read @src/li|"), { character: "@", query: "src/li", start: 5, end: 12 });
    assert.deepEqual(at("use\t$rev|"), { character: "$", query: "rev", start: 4, end: 8 });
  });

  test("the same characters inside text do not", () => {
    for (const text of ["", "|", "and/or|", "see /etc|", "me@example.com|", "US$5|", "/plan |", "/plan it|", "|/plan", "@a b|"])
      assert.equal(at(text.includes("|") ? text : `${text}|`), null, text);
  });

  test("only the characters that have a menu", () => {
    assert.equal(at("@src|", ["/", "$"]), null);
  });

  test("a caret outside the text counts as its end", () => {
    assert.equal(findTrigger("$a", 99, ALL)?.query, "a");
    assert.equal(findTrigger("$a", -1, ALL), null);
  });
});

test("a pick takes the place of what was typed", () => {
  const pick = (marked: string, replacement: string) => {
    const next = replaceTrigger(marked.replace("|", ""), at(marked)!, replacement);
    return `${next.text.slice(0, next.caret)}|${next.text.slice(next.caret)}`;
  };
  assert.equal(pick("read @li| please", "@src/limit.ts "), "read @src/limit.ts |please");
  assert.equal(pick("/pl|", ""), "|");
  assert.equal(pick("a\n$re|\nb", "$review "), "a\n$review |\nb");
});
