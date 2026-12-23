import { afterEach, beforeEach, describe, test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { exportProblems } from "./exportProblems";

describe("exported app", () => {
  let out = "";
  const add = (name: string, text = "") => writeFileSync(join(out, name), text);

  beforeEach(() => {
    out = mkdtempSync(join(tmpdir(), "aidex-export-"));
    add("index.html", '<html><link rel="stylesheet" href="/a.css"><body style="color:red"></body></html>');
    add("a.css", '@font-face{src:url(../media/inter.woff2)}.b{background:url("data:image/svg+xml,x")}');
    add("a.js", 'const label = "WebAssembly";');
    add("inter.woff2");
    add("THIRD_PARTY_NOTICES.md");
  });
  afterEach(() => rmSync(out, { recursive: true, force: true }));

  test("a self-contained export has no problems", () => assert.deepEqual(exportProblems(out), []));

  test("the framework's own not-found page may keep its style tag", () => {
    add("404.html", "<style>a{}</style>");
    assert.deepEqual(exportProblems(out), []);
  });

  for (const [what, name, text, expected] of [
    ["a style tag", "index.html", "<html><style>a{}</style></html>", /index\.html: contains a <style> tag/],
    ["a WebAssembly file", "onig.wasm", "", /onig\.wasm/],
    ["code that starts WebAssembly", "b.js", "WebAssembly.instantiate(bytes)", /b\.js: uses WebAssembly/],
    ["a remote font", "b.css", "@font-face{src:url(https://fonts.example/x.woff2)}", /b\.css: loads something from the network/],
    ["a remote stylesheet", "b.css", '@import "//fonts.example/x.css";', /b\.css: loads something from the network/],
    ["an inlined font", "b.css", "@font-face{src:url(data:font/woff2;base64,AA)}", /b\.css: contains an inlined font/],
  ] as const) {
    test(`reports ${what}`, () => {
      add(name, text);
      const problems = exportProblems(out);
      assert.equal(problems.length, 1);
      assert.match(problems[0], expected);
    });
  }

  test("reports missing notices and fonts", () => {
    rmSync(join(out, "inter.woff2"));
    rmSync(join(out, "THIRD_PARTY_NOTICES.md"));
    assert.deepEqual(exportProblems(out), ["no bundled font", "no THIRD_PARTY_NOTICES.md"]);
  });
});
