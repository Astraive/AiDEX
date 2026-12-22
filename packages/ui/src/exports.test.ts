import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { stripComments } from "./tokens/stylesheets";

const PACKAGE = fileURLToPath(new URL("..", import.meta.url));
const { exports } = JSON.parse(readFileSync(join(PACKAGE, "package.json"), "utf8")) as { exports: Record<string, string> };

describe("package entry points", () => {
  test("every export points at a file", () => {
    for (const [name, path] of Object.entries(exports)) assert.ok(existsSync(join(PACKAGE, path)), `${name} -> ${path}`);
  });

  test("every component family has its own export", () => {
    const families = readdirSync(join(PACKAGE, "src", "components"), { withFileTypes: true })
      .filter((entry) => entry.isDirectory() && entry.name !== "ui")
      .map((entry) => `./src/components/${entry.name}/index.ts`);
    const paths = Object.values(exports);
    assert.deepEqual(families.filter((path) => !paths.includes(path)), []);
  });

  test("vendored sources are not exported", () => {
    assert.deepEqual(Object.values(exports).filter((path) => path.includes("/components/ui/")), []);
  });

  test("index files only re-export", () => {
    for (const path of Object.values(exports).filter((name) => name.endsWith("index.ts"))) {
      const source = stripComments(readFileSync(join(PACKAGE, path), "utf8")).replace(/^\s*\/\/.*$/gm, "");
      const rest = source.replace(/export (?:type )?(?:\*|\{[^}]*\})(?: from "[^"]+")?;/g, "").trim();
      assert.equal(rest, "", path);
    }
  });
});
