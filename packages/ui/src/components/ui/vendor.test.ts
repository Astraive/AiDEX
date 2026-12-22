import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const SRC = join(HERE, "..", "..");

/** Every component the later screens wrap. A missing file would send a slice back to the generator. */
const COMPONENTS =
  `alert alert-dialog attachment avatar badge bubble button card checkbox code-block collapsible command context-menu
   dialog dropdown-menu empty field hover-card input input-group item kbd label marker message message-scroller popover
   progress questionnaire radio-group resizable scroll-area select separator sheet sidebar skeleton switch table tabs
   textarea toast tooltip trace`.split(/\s+/);

/** Pictures, icons and grips that keep their size in every density. Everything else is a control. */
const FIXED_SIZES: Record<string, readonly string[]> = {
  "alert-dialog.tsx": ["size-10", "size-6"],
  "attachment.tsx": ["size-6"],
  "avatar.tsx": ["size-10", "size-5", "size-6", "size-8"],
  "empty.tsx": ["size-8"],
  "field.tsx": ["h-5"],
  "item.tsx": ["size-10", "size-6", "size-8"],
  "questionnaire.tsx": ["size-5"],
  "resizable.tsx": ["h-6"],
};

const read = (path: string) => readFileSync(path, "utf8");
const files = readdirSync(HERE).filter((name) => /\.tsx$/.test(name));
const vendored = [
  ...files.map((name) => join(HERE, name)),
  join(SRC, "hooks", "use-highlighted-code.ts"),
  join(SRC, "hooks", "use-mobile.ts"),
  join(SRC, "lib", "highlighter.tsx"),
];

describe("vendored components", () => {
  test("the full set is here", () => {
    assert.deepEqual(files.map((name) => name.replace(/\.tsx$/, "")).sort(), [...COMPONENTS].sort());
  });

  test("no control has a fixed height, so density reaches all of them", () => {
    for (const name of files) {
      const fixed = [...read(join(HERE, name)).matchAll(/(?<![\w-])(?:min-)?(?:h|size)-(?:[5-9]|1[0-2])(?![\w.])/g)];
      const found = [...new Set(fixed.map((match) => match[0]))].sort();
      assert.deepEqual(found, FIXED_SIZES[name] ?? [], `${name} sets a fixed size; use --aidex-control-* or --aidex-row-*`);
    }
  });

  test("imports stay inside the package and off the agent and WebAssembly entry points", () => {
    for (const path of vendored) {
      const source = read(path);
      assert.doesNotMatch(source, /@ui-sdk\/react\/agent|engine\/oniguruma|\.wasm/, path);
      for (const [, specifier] of source.matchAll(/from "(#[^"]+)"/g)) {
        const target = join(SRC, specifier.slice(1));
        assert.ok(existsSync(`${target}.ts`) || existsSync(`${target}.tsx`), `${path} imports ${specifier}`);
      }
    }
  });
});
