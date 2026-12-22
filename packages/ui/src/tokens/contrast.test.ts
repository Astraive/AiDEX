import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { accentPresets } from "../themes/accents";
import { composite, contrastRatio, resolveColor, type Rgba } from "./contrast";
import { block, blocks, declared, read, sourceFiles } from "./stylesheets";

const SRC = fileURLToPath(new URL("..", import.meta.url));
const TEXT_MINIMUM = 4.5;
/** Chart fills are not text, so the limit for graphics applies. */
const GRAPHIC_MINIMUM = 3;

const PRESETS: readonly string[] = accentPresets.map(({ value }) => value);
/** The accent picker takes any color, so the extremes have to work as text too. */
const CUSTOM = ["#000000", "#ffffff", "#ff0000", "#00ff00", "#0000ff", "#ffff00", "#ff00ff", "#00ffff", "#808080", "#301010"];

const PREFIX = "--aidex-";

/** Text sits directly on these. */
const SURFACES = ["bg", "surface", "surface-raised", "surface-hover", "surface-strong"];
/** Hover fill of icon buttons and the key hints. Only body text goes on it. */
const LIFTED = "surface-stronger";
const TEXT = [
  "text",
  "text-secondary",
  "text-muted",
  "accent-text",
  "link",
  "success",
  "warning",
  "danger",
  "diff-addition",
  "diff-deletion",
  "diff-modified",
];
const STATUS = ["success", "warning", "danger", "diff-addition", "diff-deletion"];
/** The strongest share of its own color a status text may have behind it. */
const STATUS_TINT = 15;

type Theme = "dark" | "light";
const THEMES: readonly Theme[] = ["dark", "light"];

function variables(theme: Theme, accent: string = PRESETS[0]): Map<string, string> {
  const root = block(read(join(SRC, "tokens", "tokens.css")), ":root").declarations;
  const light = block(read(join(SRC, "styles.css")), 'html[data-theme="light"]').declarations;
  return new Map([...root, ...(theme === "light" ? light : []), ["--aidex-color-accent", accent]]);
}

const token = (name: string) => `var(${PREFIX}color-${name})`;
const tint = (color: string, percent: number) => `color-mix(in srgb, ${color} ${percent}%, transparent)`;

/** Fails with every pair that is too close, so one run shows the whole damage. */
function check(minimum: number, pairs: (measure: (text: string, ...layers: string[]) => void, theme: Theme) => void, accents: readonly string[] = PRESETS) {
  const failures: string[] = [];
  for (const theme of THEMES) {
    for (const accent of accents) {
      const names = variables(theme, accent);
      // `layers` go from the opaque surface up; a see-through text color is painted on the result.
      const measure = (text: string, ...layers: string[]) => {
        const ground = layers.map((layer) => resolveColor(layer, names)).reduce((below, layer) => composite(layer, below));
        const ratio = contrastRatio(composite(resolveColor(text, names), ground), ground);
        if (ratio < minimum) failures.push(`${theme} ${accent}: ${text} on ${layers.join(" + ")} is ${ratio.toFixed(2)}`);
      };
      pairs(measure, theme);
    }
  }
  assert.deepEqual([...new Set(failures)], []);
}

const modules = sourceFiles(SRC).filter((path) => path.endsWith(".module.css"));
const rules = modules.flatMap((path) => blocks(read(path)).map((b) => ({ ...b, file: relative(SRC, path).replace(/\\/g, "/") })));

describe("text contrast", () => {
  test("the calculator agrees with known values", () => {
    const ratio = (a: string, b: string) => contrastRatio(resolveColor(a, new Map()), resolveColor(b, new Map())).toFixed(2);
    assert.equal(ratio("#000000", "#ffffff"), "21.00");
    assert.equal(ratio("#767676", "#ffffff"), "4.54");
    assert.deepEqual(resolveColor("color-mix(in srgb, #ff0000 25%, #0000ff)", new Map()), [63.75, 0, 191.25, 1]);
    assert.deepEqual(resolveColor(tint("#ff0000", 40), new Map()), [255, 0, 0, 0.4]);
    // A limit the color already meets changes nothing.
    const same = resolveColor("oklch(from #1a8cff min(l, 0.9) c h)", new Map());
    assert.deepEqual(same.map(Math.round), [26, 140, 255, 1]);
    assert.throws(() => resolveColor("rebeccapurple", new Map()), /Unsupported/);
  });

  test("every text color reads on every surface, with any accent", () => {
    check(
      TEXT_MINIMUM,
      (measure) => {
        for (const surface of SURFACES) for (const text of TEXT) measure(token(text), token(surface));
        for (const text of ["text", "text-secondary"]) measure(token(text), token(LIFTED));
      },
      [...PRESETS, ...CUSTOM],
    );
  });

  test("every text color reads on the accent tint", () => {
    check(TEXT_MINIMUM, (measure) => {
      for (const text of TEXT) measure(token(text), token("accent-soft"));
    });
  });

  test("status text reads on a tint of its own color", () => {
    check(TEXT_MINIMUM, (measure) => {
      for (const surface of SURFACES) for (const status of STATUS) measure(token(status), token(surface), tint(token(status), STATUS_TINT));
    });
  });

  test("text on an accent fill reads, also on hover", () => {
    check(TEXT_MINIMUM, (measure) => {
      for (const fill of ["accent", "accent-hover"]) measure(token("on-accent"), token(fill));
    });
  });

  test("text reads on diff rows and on changed words inside them", () => {
    check(TEXT_MINIMUM, (measure) => {
      for (const text of ["text", "text-secondary", "text-muted"]) measure(token(text), token("diff-bg"));
      for (const side of ["addition", "deletion"]) {
        const row = token(`diff-${side}-bg`);
        for (const text of ["text", "text-secondary", `diff-${side}`]) measure(token(text), row);
        measure(token("text"), row, token(`diff-${side}-emphasis`));
      }
    });
  });

  test("every rule that sets both a color and a background is readable", () => {
    // These take their color from a variable the component sets; the tone tests above cover the values.
    const variable = /var\(--(?!aidex-)/;
    check(TEXT_MINIMUM, (measure) => {
      for (const { body } of rules) {
        const color = declared(body, "color");
        const background = declared(body, "background") ?? declared(body, "background-color");
        if (!color || !background || /inherit|currentColor|none|gradient/.test(color + background)) continue;
        if (variable.test(color) || variable.test(background)) continue;
        for (const surface of SURFACES) measure(color, token(surface), background);
      }
    });
  });

  test("components use only checked text colors", () => {
    const known = [...TEXT, "on-accent"].map(token);
    // Set by the component to one of the status or text tokens.
    const local = ["var(--meter-color)", "var(--tile-tone)"];
    const brand = "icons/brands/BrandIcon.module.css";
    const stray = rules
      .filter(({ file }) => file !== brand)
      .map(({ file, body, selector }) => ({ file, selector, color: declared(body, "color") }))
      .filter(({ color }) => color && !/^(inherit|currentColor)$/.test(color) && ![...known, ...local].includes(color))
      .map(({ file, selector, color }) => `${file} ${selector}: ${color}`);
    assert.deepEqual(stray, [], "Use a color from the list above, or add the new one to it.");
  });

  test("status tints stay within the checked strength", () => {
    const strong: string[] = [];
    for (const { file, selector, body } of rules) {
      const background = declared(body, "background") ?? "";
      const share = /var\(--aidex-color-(?:success|warning|danger)\) ([\d.]+)%/.exec(background)?.[1];
      if (share && Number(share) > STATUS_TINT) strong.push(`${file} ${selector}: ${share}%`);
    }
    for (const path of sourceFiles(join(SRC, "components", "ui"))) {
      for (const [utility, share] of read(path).matchAll(/bg-(?:destructive|success|warning)\/(\d+)/g)) {
        if (Number(share) > STATUS_TINT) strong.push(`${relative(SRC, path)}: ${utility}`);
      }
    }
    assert.deepEqual(strong, []);
  });
});

describe("utility contrast", () => {
  const map = blocks(read(join(SRC, "styles", "shadcn.css")));
  /** Tailwind color name to the CSS that defines it, e.g. `muted-foreground` to `var(--aidex-color-text-muted)`. */
  const colors = new Map<string, string>();
  const shadcn = new Map(
    [...map.find((b) => b.selector.endsWith(":root"))!.body.matchAll(/(--[\w-]+):\s*([^;]+);/g)].map((m) => [m[1], m[2]]),
  );
  for (const [, name, value] of map.find((b) => b.selector.endsWith("@theme inline"))!.body.matchAll(/--color-([\w-]+):\s*([^;]+);/g)) {
    const local = /^var\((--[\w-]+)\)$/.exec(value)?.[1] ?? "";
    colors.set(name, shadcn.get(local) ?? value);
  }
  const color = (name: string, alpha?: string) => {
    const value = colors.get(name);
    assert.ok(value, `unknown color ${name}`);
    return alpha ? tint(value, Number(alpha)) : value;
  };

  /** Text on its own fill. Everything else sits on a surface or on one of the fills below. */
  const PAIRED = ["primary-foreground", "sidebar-primary-foreground", "background"];
  const FILLS: (string | [name: string, alpha: string])[] = [
    "background",
    "card",
    "popover",
    "secondary",
    "muted",
    "accent",
    "sidebar",
    "sidebar-accent",
    ["muted", "50"],
    ["input", "20"],
  ];
  /** Fields, and the hover of outline buttons. A disabled field has the 50% fill in both themes, which is exempt. */
  const DARK_FILLS: typeof FILLS = [
    ["input", "30"],
    ["input", "50"],
  ];

  test("every text utility reads on every fill", () => {
    const used = new Set<string>();
    for (const path of sourceFiles(SRC)) {
      if (!path.endsWith(".tsx") || path.endsWith(".test.tsx")) continue;
      for (const match of read(path).matchAll(/(?<![\w-])text-([a-z][a-z0-9-]*)(?:\/(\d+))?(?![\w-])/g)) {
        if (colors.has(match[1]) && !PAIRED.includes(match[1])) used.add(match[2] ? `${match[1]}/${match[2]}` : match[1]);
      }
    }
    assert.ok(used.has("muted-foreground") && used.has("link"));
    assert.ok(!used.has("primary"), "primary is a fill; use accent-text or link for text");
    check(TEXT_MINIMUM, (measure, theme) => {
      for (const entry of used) {
        const [name, alpha] = entry.split("/");
        for (const fill of theme === "dark" ? [...FILLS, ...DARK_FILLS] : FILLS) {
          const layer = typeof fill === "string" ? color(fill) : color(fill[0], fill[1]);
          for (const surface of ["bg", "surface", "surface-raised"]) measure(color(name, alpha), token(surface), layer);
        }
      }
      measure(color("primary-foreground"), color("primary"));
      measure(color("primary-foreground"), color("primary-hover"));
      measure(color("sidebar-primary-foreground"), color("sidebar-primary"));
      // Tooltips are inverted, and so is a key hint inside one.
      measure(color("background"), color("foreground"));
      measure(color("background"), color("foreground"), color("background", theme === "dark" ? "10" : "20"));
    });
  });

  test("the light theme has no input fill stronger than the checked one", () => {
    const strong: string[] = [];
    for (const path of sourceFiles(join(SRC, "components", "ui"))) {
      for (const [utility, share] of read(path).matchAll(/(?<=[\s"])[^\s"]*bg-input\/(\d+)/g)) {
        if (Number(share) > 20 && !/dark:|disabled/.test(utility)) strong.push(`${relative(SRC, path)}: ${utility}`);
      }
    }
    assert.deepEqual(strong, []);
  });

  test("highlighted code reads on code blocks and on diff rows", async () => {
    const source = read(join(SRC, "lib", "highlighter.tsx"));
    const themes = [...source.matchAll(/import\("(shiki\/themes\/([\w-]+)\.mjs)"\)/g)].map((match) => match[1]);
    assert.equal(themes.length, 2);
    const diff = read(join(SRC, "components", "diff", "CodeDiffRenderer.tsx"));
    for (const specifier of themes) assert.ok(diff.includes(`"${/([\w-]+)\.mjs$/.exec(specifier)?.[1]}"`), `${specifier} in the diff`);
    const resolve = createRequire(import.meta.url).resolve;
    for (const specifier of themes) {
      const { default: data } = (await import(resolve(specifier))) as {
        default: { type: Theme; tokenColors: { settings: { foreground?: string; background?: string } }[] };
      };
      const names = variables(data.type);
      const at = (name: string) => resolveColor(token(name), names);
      const grounds = [at("surface"), at("bg")];
      if (data.type === "dark") grounds.push(...grounds.map((ground) => composite(resolveColor(color("input", "30"), names), ground)));
      grounds.push(at("diff-bg"), at("diff-addition-bg"), at("diff-deletion-bg"));
      for (const { settings } of data.tokenColors) {
        // A token with its own background brings its own pair.
        if (!settings.foreground || settings.background) continue;
        const text: Rgba = resolveColor(settings.foreground, names);
        for (const ground of grounds) {
          const ratio = contrastRatio(composite(text, ground), ground);
          assert.ok(ratio >= TEXT_MINIMUM, `${specifier} ${settings.foreground} is ${ratio.toFixed(2)}`);
        }
      }
    }
  });
});

describe("chart contrast", () => {
  test("every series color stands out from the surfaces charts sit on", () => {
    check(GRAPHIC_MINIMUM, (measure) => {
      for (const series of [1, 2, 3, 4, 5, 6]) {
        for (const surface of ["bg", "surface", "surface-raised", "surface-hover"]) measure(`var(${PREFIX}chart-${series})`, token(surface));
      }
    });
  });
});
