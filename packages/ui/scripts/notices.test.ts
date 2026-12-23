import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("../../..", import.meta.url));
const notices = readFileSync(join(ROOT, "THIRD_PARTY_NOTICES.md"), "utf8");

describe("third-party notices", () => {
  test("every package an app is built from is listed", () => {
    const missing: string[] = [];
    for (const workspace of ["apps/desktop", "apps/installer", "packages/client", "packages/ui"]) {
      const { dependencies } = JSON.parse(readFileSync(join(ROOT, workspace, "package.json"), "utf8")) as {
        dependencies: Record<string, string>;
      };
      for (const name of Object.keys(dependencies)) {
        if (!name.startsWith("@aidex/") && !notices.includes(`| ${name} |`)) missing.push(name);
      }
    }
    assert.deepEqual(missing, [], "Run `bun run --cwd packages/ui notices` and commit the result.");
  });

  test("copied sources and fonts are listed, and the license texts are in full", () => {
    for (const name of ["shadcn/ui (component sources)", "LobeHub icons (brand marks)", "Inter", "JetBrains Mono"]) {
      assert.ok(notices.includes(`| ${name} |`), name);
    }
    assert.match(notices, /Permission is hereby granted, free of charge/);
    assert.match(notices, /TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION/);
    assert.match(notices, /SIL OPEN FONT LICENSE Version 1\.1/);
  });

  test("no line of a license's terms is taken for a copyright line", () => {
    const flat = (text: string) => text.replace(/\s+/g, " ").trim();
    const all = flat(notices);
    for (const font of ["inter", "jetbrains-mono"]) {
      const license = readFileSync(join(ROOT, "packages", "ui", "src", "fonts", font, "LICENSE.txt"), "utf8");
      const [holder, ...terms] = license.trim().split("\n");
      assert.ok(all.includes(flat(holder)), font);
      assert.ok(all.includes(flat(terms.join("\n"))), font);
    }
    assert.doesNotMatch(notices, /^- .*copyright (?:holder|statement|notice|owner)/im);
  });
});
