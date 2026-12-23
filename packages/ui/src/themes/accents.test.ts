import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { contrastRatio, parseHex, resolveColor } from "../tokens/contrast";
import { block, read } from "../tokens/stylesheets";
import { DEFAULT_ACCENT, accentHover, accentPresets, applyAccent, textOnAccent } from "./accents";
import { TEXT_CONTRAST } from "./readable";

const TOKENS = new Map(block(read(join(fileURLToPath(new URL("..", import.meta.url)), "tokens", "tokens.css")), ":root").declarations);

/** The inline properties `applyAccent` leaves on `<html>`. */
function applied(color: string): Map<string, string> {
  const properties = new Map<string, string>();
  const style = { setProperty: (name: string, value: string) => properties.set(name, value) };
  applyAccent(color, { style } as unknown as HTMLElement);
  return properties;
}

function ratio(properties: Map<string, string>, fill: "accent" | "accent-hover"): number {
  const color = (name: string) => parseHex(properties.get(`--aidex-color-${name}`)!)!;
  return contrastRatio(color("on-accent"), color(fill));
}

describe("text on an accent fill", () => {
  test("reads on any accent, also under the pointer", () => {
    const unreadable: string[] = [];
    // 16 steps per channel plus every gray: 4,352 accents.
    const channels = Array.from({ length: 16 }, (_, step) => step * 17);
    const accents = channels.flatMap((red) => channels.flatMap((green) => channels.map((blue) => [red, green, blue])));
    for (let gray = 0; gray <= 255; gray++) accents.push([gray, gray, gray]);
    for (const channel of accents) {
      const accent = `#${channel.map((value) => value.toString(16).padStart(2, "0")).join("")}`;
      const properties = applied(accent);
      assert.equal(properties.get("--aidex-color-accent"), accent);
      for (const fill of ["accent", "accent-hover"] as const) {
        const measured = ratio(properties, fill);
        if (measured < TEXT_CONTRAST) unreadable.push(`${accent} ${fill} ${measured.toFixed(2)}`);
      }
    }
    assert.deepEqual(unreadable, []);
  });

  test("the presets look as the stylesheet draws them", () => {
    for (const { value } of accentPresets) {
      const accent = parseHex(value)!;
      const variables = new Map([...TOKENS, ["--aidex-color-accent", value]]);
      const text = textOnAccent(accent);
      assert.deepEqual(text, resolveColor("var(--aidex-color-on-accent)", variables), value);
      assert.deepEqual(accentHover(accent, text), resolveColor("var(--aidex-color-accent-hover)", variables), value);
    }
  });

  test("a value that is not an opaque hex color counts as the default accent", () => {
    for (const value of ["", "red", "var(--x)", "url(#a)", "#12345", "#1a8cff80", "#1a8cff;color:red"]) {
      assert.deepEqual(applied(value), applied(DEFAULT_ACCENT), value);
    }
  });
});
