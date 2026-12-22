import { after, before, describe, test } from "node:test";
import assert from "node:assert/strict";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const PACKAGE = fileURLToPath(new URL("../..", import.meta.url));

/** Joined here because Tailwind also reads this file: written whole, the classes would end up in the real CSS. */
const APP_CLASSES = [["bg", "fuchsia", "500"].join("-"), ["p", "[13px]"].join("-")].join(" ");
const SHARED_CLASSES = ["bg-primary", ["p", "[17px]"].join("-")].join(" ");

type PostCss = (plugins: unknown[]) => { process(css: string, options: { from: string }): Promise<{ css: string }> };

/** Compiles `<root>/packages/ui/src/styles.css` the way an app in `<root>/apps/desktop` does. */
async function compile(root: string): Promise<string> {
  // postcss belongs to the Tailwind plugin, so it is resolved from there.
  const plugin = createRequire(join(PACKAGE, "package.json")).resolve("@tailwindcss/postcss");
  const tailwind = createRequire(plugin)("@tailwindcss/postcss") as (options: { base: string }) => unknown;
  const postcss = createRequire(plugin)("postcss") as PostCss;
  const entry = join(root, "packages", "ui", "src", "styles.css");
  const css = readFileSync(entry, "utf8");
  return (await postcss([tailwind({ base: join(root, "apps", "desktop") })]).process(css, { from: entry })).css;
}

describe("utility scope", () => {
  let root = "";
  let css = "";

  before(async () => {
    root = mkdtempSync(join(tmpdir(), "aidex-ui-scope-"));
    const ui = join(root, "packages", "ui");
    const app = join(root, "apps", "desktop", "src");
    mkdirSync(join(ui, "src"), { recursive: true });
    mkdirSync(app, { recursive: true });
    for (const path of ["styles.css", "tokens", "styles"]) {
      cpSync(join(PACKAGE, "src", path), join(ui, "src", path), {
        recursive: true,
        filter: (source) => !/\.tsx?$/.test(source),
      });
    }
    symlinkSync(join(PACKAGE, "node_modules"), join(ui, "node_modules"), "junction");
    writeFileSync(join(ui, "src", "Shared.tsx"), `export const a = <i className="${SHARED_CLASSES}" />;\n`);
    writeFileSync(join(app, "Screen.tsx"), `export const b = <i className="${APP_CLASSES}" />;\n`);
    css = await compile(root);
  });

  after(() => rmSync(root, { recursive: true, force: true }));

  test("a class used in packages/ui produces CSS", () => {
    assert.match(css, /\.bg-primary\s*\{/);
    assert.match(css, /padding:\s*17px/);
  });

  test("a class used only in an app produces no CSS", () => {
    assert.doesNotMatch(css, /fuchsia/);
    assert.doesNotMatch(css, /padding:\s*13px/);
  });

  test("utilities read the live tokens instead of copied values", () => {
    const rule = /\.bg-primary\s*\{([^}]*)\}/.exec(css)?.[1] ?? "";
    assert.match(rule, /var\(--primary\)/);
    assert.match(css, /--primary:\s*var\(--aidex-color-accent\)/);
  });

  test("the ui-sdk layer comes first, and element resets are layered", () => {
    const layers = [...css.matchAll(/@layer ([\w, -]+?)\s*[;{]/g)].flatMap((match) => match[1].split(/,\s*/));
    const order = [...new Set(layers)].filter((name) => name !== "properties");
    assert.deepEqual(order.slice(0, 5), ["ui-sdk", "theme", "base", "components", "utilities"]);
    // postcss keeps top-level rules at the start of a line, so an unlayered reset would match here.
    assert.doesNotMatch(css, /^(?:\*|body|button|input|textarea|select|:focus-visible)[\s,{]/m);
  });
});
