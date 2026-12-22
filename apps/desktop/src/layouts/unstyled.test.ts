import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const files = readdirSync(root, { recursive: true, encoding: "utf8" });

// CLAUDE.md, "Desktop UI": screens only compose `@aidex/ui`; new visuals go in `packages/ui`.
test("the desktop app has no stylesheets, class names, or inline styles of its own", () => {
  assert.ok(files.includes(join("app", "page.tsx")), "the source tree was scanned");
  assert.deepEqual(
    files.filter((file) => /\.(css|scss|sass|less)$/.test(file)),
    [],
  );
  assert.deepEqual(
    files.filter(
      (file) => file.endsWith(".tsx") && /\b(className|style)=/.test(readFileSync(join(root, file), "utf8")),
    ),
    [],
  );
});
