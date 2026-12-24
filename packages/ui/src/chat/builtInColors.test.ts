import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { block, blocks, read } from "../tokens/stylesheets";

const SRC = fileURLToPath(new URL("..", import.meta.url));
const pinned = read(join(SRC, "chat", "builtInColors.module.css"));

/** Every custom property a rule sets, in order. */
function properties(body: string): [string, string][] {
  return [...body.matchAll(/(--[\w-]+)\s*:\s*([^;]+);/g)].map((match) => [match[1], match[2].trim().replace(/\s+/g, " ")]);
}

const isColor = ([name]: [string, string]) => name.startsWith("--aidex-color-");
const values = (css: string, selector: string) => Object.fromEntries(properties(block(css, selector).body));

describe("built-in colors", () => {
  test("the dark colors are the ones the app ships, and none is missing", () => {
    const tokens = properties(block(read(join(SRC, "tokens", "tokens.css")), ":root").body).filter(isColor);
    // The Tailwind names are resolved where they are set, so they have to be set here again too.
    const names = properties(blocks(read(join(SRC, "styles", "shadcn.css"))).find((rule) => rule.selector.endsWith(":root"))!.body);
    const aliases = names.filter(([, value]) => /^var\(--aidex-color-/.test(value));
    assert.ok(tokens.length > 20 && aliases.length > 20);
    assert.deepEqual(values(pinned, ".builtInColors"), Object.fromEntries([...tokens, ...aliases]));
  });

  test("the light colors are the ones the app ships", () => {
    const light = properties(block(read(join(SRC, "styles.css")), 'html[data-theme="light"]').body).filter(isColor);
    assert.deepEqual(values(pinned, ':global(html[data-theme="light"]) .builtInColors'), Object.fromEntries(light));
  });
});
