import { test } from "node:test";
import assert from "node:assert/strict";
import { countedGaps, reorders, visibleHost, visibleText } from "./visibleText";

test("ordinary text in any script is left alone", () => {
  for (const text of ["npm run build\n\tdone\r\n", "Größe, 日本語, نمی\u200cخواهم, 👩\u200d💻"])
    assert.equal(visibleText(text), text);
});

test("characters that cannot be seen are shown as codes", () => {
  assert.equal(visibleText("a\u202eb"), "a\\u{202e}b");
  assert.equal(visibleText("pay\u200bpal\u2066\ufeff"), "pay\\u{200b}pal\\u{2066}\\u{feff}");
  assert.equal(visibleText("rm\u200d -rf\u3164"), "rm\\u{200d} -rf\\u{3164}");
  assert.equal(visibleText("safe\rrm -rf ~\u001b[2K"), "safe\\u{d}rm -rf ~\\u{1b}[2K");
});

test("a gap that hides the end of a line is counted instead of drawn", () => {
  assert.equal(countedGaps(`ls${" ".repeat(150)}; rm -rf ~`), "ls [150 spaces] ; rm -rf ~");
  const indented = `if x:\n${" ".repeat(60)}return  1`;
  assert.equal(countedGaps(indented), indented);
});

test("a server name shows letters that only look Latin", () => {
  assert.equal(visibleHost("github.com"), "github.com");
  assert.equal(visibleHost("g\u0456thub.com"), "g\\u{456}thub.com");
});

test("only characters that turn the reading direction count as reordering", () => {
  assert.equal(reorders("שלום a\u200bb"), false);
  assert.equal(reorders("a\u2067b"), true);
});
