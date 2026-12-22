import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const read = (...path: string[]) => readFileSync(join(HERE, ...path), "utf8");
const css = read("fonts.css");
const faces = [...css.matchAll(/@font-face \{([^}]*)\}/g)].map(([, body]) => ({
  family: /font-family: "([^"]+)"/.exec(body)?.[1],
  style: /font-style: (\w+)/.exec(body)?.[1],
  url: /url\("([^"]+)"\)/.exec(body)?.[1] ?? "",
}));

describe("bundled fonts", () => {
  test("both families have an upright and an italic, since the page never fakes one", () => {
    for (const family of ["Inter", "JetBrains Mono"]) {
      for (const style of ["normal", "italic"]) {
        assert.ok(faces.some((face) => face.family === family && face.style === style), `${family} ${style}`);
      }
    }
  });

  test("every face is a local woff2 file, and every file is used", () => {
    for (const { url } of faces) {
      assert.match(url, /^\.\/[\w-]+\/[\w-]+\.woff2$/);
      assert.equal(readFileSync(join(HERE, url)).subarray(0, 4).toString("latin1"), "wOF2", url);
    }
    const files = ["inter", "jetbrains-mono"].flatMap((dir) =>
      readdirSync(join(HERE, dir)).filter((name) => name.endsWith(".woff2")).map((name) => `./${dir}/${name}`),
    );
    assert.deepEqual(faces.map(({ url }) => url).sort(), files.sort());
  });

  test("the font stacks start with the bundled families and each comes with its license", () => {
    const tokens = read("..", "tokens", "tokens.css");
    for (const [name, family] of [["sans", "Inter"], ["display", "Inter"], ["mono", "JetBrains Mono"]]) {
      assert.ok(tokens.includes(`--aidex-font-${name}: "${family}",`), name);
    }
    for (const dir of ["inter", "jetbrains-mono"]) assert.match(read(dir, "LICENSE.txt"), /SIL OPEN FONT LICENSE Version 1\.1/);
  });
});
