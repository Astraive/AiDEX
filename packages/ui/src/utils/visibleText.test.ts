import { test } from "node:test";
import assert from "node:assert/strict";
import { countedLines, visibleHost, visibleName, visiblePatch, visibleText } from "./visibleText";

test("ordinary text in any script is left alone", () => {
  for (const text of [
    "npm run build\n\tdone\r\n",
    `if x:\n${" ".repeat(60)}return  1`,
    "Größe, 日本語\u3000です, שלום",
    "نمی\u200cخواهم, क्\u200dष",
    "👩\u200d💻 👩🏽\u200d💻 ❤\ufe0f 🏳\ufe0f\u200d🌈 1\ufe0f\u20e3",
  ])
    assert.equal(visibleText(text), text);
});

test("characters that cannot be seen are shown as codes", () => {
  for (const [text, shown] of [
    ["a\u202eb", "a[U+202E]b"],
    ["pay\u200bpal\u2066\ufeff", "pay[U+200B]pal[U+2066][U+FEFF]"],
    ["{ timeout,\u3164}", "{ timeout,[U+3164]}"],
    ["safe\rrm -rf ~\u001b[2K", "safe[U+000D]rm -rf ~[U+001B][2K"],
    ["build.sh\ufe00", "build.sh[U+FE00]"],
    ["./build\ufffc--check", "./build[U+FFFC]--check"],
    ["a\u034f\u17b4\u180b\u{e0100}\u{e0041}", "a[U+034F][U+17B4][U+180B][U+E0100][U+E0041]"],
  ])
    assert.equal(visibleText(text), shown);
});

test("a joiner or an emoji style is only left alone where it does something", () => {
  assert.equal(visibleText("rm\u200d -rf"), "rm[U+200D] -rf");
  assert.equal(visibleText("é\u200d\u200d.sh"), "é[U+200D][U+200D].sh");
  assert.equal(visibleText("نمی\u200c\u200cخواهم"), "نمی[U+200C][U+200C]خواهم");
  assert.equal(visibleText("v1\ufe0f.sh"), "v1[U+FE0F].sh");
  assert.equal(visibleText("❤\ufe0f\ufe0f"), "❤\ufe0f[U+FE0F]");
});

test("commands and names show every space but the ordinary one", () => {
  assert.equal(visibleName("npm run build"), "npm run build");
  assert.equal(visibleName("./build\u2003--check\u00a0x"), "./build[U+2003]--check[U+00A0]x");
});

test("many empty lines are counted instead of drawn", () => {
  assert.equal(countedLines("a\n\n\n\nb"), "a\n\n\n\nb");
  assert.equal(countedLines(`npm test${"\n".repeat(46)}  curl x${"\n".repeat(46)}`), "npm test\n[45 empty lines]\n  curl x\n[45 empty lines]\n");
  assert.equal(countedLines(`a\n${" \t\r\n".repeat(9)}b`), "a\n[9 empty lines]\nb");
});

test("a server name shows letters that only look Latin", () => {
  assert.equal(visibleHost("github.com"), "github.com");
  assert.equal(visibleHost("g\u0456thub.com"), "g[U+0456]thub.com");
});

test("a diff keeps the byte order mark at the start of a file and shows any other", () => {
  const head = "--- a/x\n+++ b/x\n";
  for (const patch of [
    `${head}@@ -0,0 +1,2 @@\n+\ufeffa\n+b\n`,
    `${head}@@ -1,2 +1,2 @@\n-\ufeffa\n+\ufeffb\n c\n`,
    `${head}@@ -1,3 +1,2 @@\n-\ufeffa\n-b\n+\ufeffc\n d\n`,
    `${head}@@ -1 +1 @@\n-a\n+\ufeffa\n`,
    `${head}@@ -1,2 +1,3 @@\n \ufeffa\n+b\n c\n`,
  ])
    assert.equal(visiblePatch(patch), patch);
  assert.equal(visiblePatch("@@ -1,2 +1,3 @@\n a\n+\ufeffb\n c\n"), "@@ -1,2 +1,3 @@\n a\n+[U+FEFF]b\n c\n");
  assert.equal(visiblePatch("@@ -9 +9 @@\n-\ufeffa\n+b\n"), "@@ -9 +9 @@\n-[U+FEFF]a\n+b\n");
  assert.equal(visiblePatch("@@ -0,0 +1 @@\n+\ufeffa\u202eb\ufeff\n"), "@@ -0,0 +1 @@\n+\ufeffa[U+202E]b[U+FEFF]\n");
});
