import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";

const source = resolve(__dirname, "..");
/** What Next.js loads by convention; everything else must be imported from here. */
const entries = ["app/page.tsx", "app/layout.tsx"];
const imports = /(?:from\s+|import\s*\(\s*|import\s+)["'](\.[^"']+)["']/g;

const isFile = (path: string) => existsSync(path) && statSync(path).isFile();

function modules(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) return modules(path);
    return /\.(tsx?|css)$/.test(entry.name) && !/\.test\.tsx?$/.test(entry.name) ? [path] : [];
  });
}

test("every source file is reachable from the app entry", () => {
  const seen = new Set<string>();
  const visit = (file: string) => {
    if (seen.has(file)) return;
    seen.add(file);
    if (file.endsWith(".css")) return;
    for (const [, specifier] of readFileSync(file, "utf8").matchAll(imports)) {
      const base = resolve(dirname(file), specifier);
      const found = [base, `${base}.ts`, `${base}.tsx`, join(base, "index.ts")].find(isFile);
      assert.ok(found, `${relative(source, file)} imports missing ${specifier}`);
      visit(found);
    }
  };
  entries.forEach((entry) => visit(join(source, entry)));
  const unreachable = modules(source).filter((file) => !seen.has(file));
  assert.deepEqual(unreachable.map((file) => relative(source, file)), []);
});
