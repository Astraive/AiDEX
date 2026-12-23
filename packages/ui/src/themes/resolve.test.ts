import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { composite, contrastRatio, luminance, parseHex, resolveColor, toHex, toOklab, type Rgba } from "../tokens/contrast";
import { onAccentFill, tooClose, unreadablePairs } from "../tokens/pairs";
import { themeDeclarations } from "../tokens/stylesheets";
import { applyTheme } from "./applyTheme";
import { BUILT_IN_THEMES } from "./builtIn";
import {
  ANSI_COLOR_KEYS,
  TERMINAL_COLOR_KEYS,
  THEME_COLOR_KEYS,
  THEME_COLOR_TOKENS,
  validateTheme,
  type Theme,
  type ThemeBase,
  type ThemeColors,
} from "./format";
import { oneOf, randomHex, seeded, type Random } from "./random";
import { THEME_TOKENS, resolveTheme, type ResolvedTheme } from "./resolve";

const SRC = fileURLToPath(new URL("..", import.meta.url));
const BASES: readonly ThemeBase[] = ["dark", "light"];

/** The tokens as the stylesheets define them. */
const stylesheet = (base: ThemeBase) => themeDeclarations(SRC, base);

const theme = (base: ThemeBase, colors: ThemeColors, rest: Partial<Theme> = {}): Theme => ({
  schemaVersion: 1,
  id: "test",
  name: "Test",
  base,
  colors,
  ...rest,
});

const ratio = (a: string, b: string) => contrastRatio(parseHex(a)!, parseHex(b)!);
/** How different two colors look (OKLab), and how far one is from gray. */
const difference = (a: string, b: string) => {
  const [first, second] = [toOklab(parseHex(a)!), toOklab(parseHex(b)!)];
  return Math.hypot(...first.map((value, index) => value - second[index]));
};
const chroma = (color: string) => Math.hypot(...toOklab(parseHex(color)!).slice(1));
const names = ({ tokens }: ResolvedTheme) => new Map<string, string>(Object.entries(tokens));

/** Any colors at all in a random part of the fields. Only the base is chosen to fit, as the format demands. */
function randomTheme(random: Random): Theme {
  const some = (keys: readonly string[], share: number) =>
    Object.fromEntries(keys.filter(() => random() < share).map((key) => [key, randomHex(random)]));
  const share = random();
  const [background, foreground] = [randomHex(random), randomHex(random)];
  const base = luminance(parseHex(background)!) < luminance(parseHex(foreground)!) ? "dark" : "light";
  const scopes = ["comment", "keyword.control", "string", "entity.name.function", "source.css support.type", "made.up", "variable - string"];
  const result = validateTheme(
    theme(base, { ...some(THEME_COLOR_KEYS, share), background, foreground }, {
      ...(random() < 0.5 ? { terminal: some(TERMINAL_COLOR_KEYS, share) } : {}),
      ...(random() < 0.5
        ? { tokenColors: scopes.map((scope) => ({ scope: [scope], settings: { foreground: randomHex(random) } })) }
        : {}),
    }),
  );
  assert.ok(result.ok, JSON.stringify(result));
  return result.theme;
}

describe("built-in themes", () => {
  test("have the values the stylesheets draw", () => {
    for (const base of BASES) {
      const css = stylesheet(base);
      const { tokens, adjustments } = resolveTheme(BUILT_IN_THEMES[base]);
      for (const token of THEME_TOKENS) {
        // The stylesheet's light focus ring is under 3:1; the engine does not give that to a theme.
        if (base === "light" && token === "--aidex-color-focus") continue;
        assert.equal(tokens[token], toHex(resolveColor(`var(${token})`, css)), `${base} ${token}`);
      }
      assert.deepEqual(adjustments, []);
    }
  });

  test("every color and chart token of the stylesheet is one a theme covers", () => {
    const colors = [...stylesheet("light").keys()].filter((name) => /^--aidex-(color|chart)-/.test(name));
    assert.deepEqual([...THEME_TOKENS].sort(), colors.sort());
  });
});

describe("theme tokens", () => {
  test("two colors are enough", () => {
    const { tokens, terminal, code, adjustments } = resolveTheme(theme("dark", { background: "#1a1b26", foreground: "#c0caf5" }));
    assert.deepEqual(adjustments, []);
    assert.equal(tokens["--aidex-color-bg"], "#1a1b26");
    assert.equal(tokens["--aidex-color-text"], "#c0caf5");
    // Each surface is a step further from the background, in its hue.
    const steps = ["bg", "surface", "surface-raised", "surface-hover", "surface-strong", "surface-stronger"].map((name) =>
      luminance(parseHex(names({ tokens } as ResolvedTheme).get(`--aidex-color-${name}`)!)!),
    );
    assert.deepEqual([...steps].sort((a, b) => a - b), steps);
    assert.equal(new Set(steps).size, steps.length);
    assert.equal(terminal.background, "#1a1b26");
    assert.equal(terminal.foreground, "#c0caf5");
    assert.equal(code.colors["editor.foreground"], "#c0caf5");
  });

  test("colors that read are kept as they are", () => {
    const colors: ThemeColors = {
      background: "#101418",
      foreground: "#e6e9ee",
      surfaceRaised: "#1b2026",
      foregroundMuted: "#a9b4c2",
      accent: "#ffcc66",
      onAccent: "#20160a",
      link: "#9ecbff",
      danger: "#ff9ba3",
      chart2: "#ffb070",
    };
    const { tokens, adjustments } = resolveTheme(theme("dark", colors));
    assert.deepEqual(adjustments, []);
    for (const [key, color] of Object.entries(colors)) {
      assert.equal(tokens[THEME_COLOR_TOKENS[key as keyof typeof THEME_COLOR_TOKENS]], color, key);
    }
  });

  test("a color that is hard to read becomes the built-in one, and is reported", () => {
    const { tokens, adjustments } = resolveTheme(
      theme("dark", { background: "#08090b", foreground: "#e6e9ee", foregroundMuted: "#3c4654", danger: "#7a1020", chart1: "#101820" }),
    );
    const builtIn = BUILT_IN_THEMES.dark.colors;
    assert.equal(tokens["--aidex-color-text-muted"], builtIn.foregroundMuted);
    assert.equal(tokens["--aidex-color-danger"], builtIn.danger);
    assert.equal(tokens["--aidex-chart-1"], builtIn.chart1);
    assert.deepEqual(
      adjustments.map(({ path, given, used, minimum }) => [path, given, used, minimum]),
      [
        ["colors.foregroundMuted", "#3c4654", builtIn.foregroundMuted, 4.5],
        ["colors.danger", "#7a1020", builtIn.danger, 4.5],
        ["colors.chart1", "#101820", builtIn.chart1, 3],
      ],
    );
    for (const { contrast, minimum } of adjustments) assert.ok(contrast >= 1 && contrast < minimum);
  });

  test("where the built-in color does not read either, it gets the nearest lightness that does", () => {
    // Lighter surfaces than the built-in ones, so the built-in red is too dark on them.
    const file = theme("dark", { background: "#22262e", foreground: "#f2f4f8", danger: "#7a1020" });
    const { tokens, adjustments } = resolveTheme(file);
    const [{ path, used }, ...others] = adjustments;
    assert.deepEqual([path, others], ["colors.danger", []]);
    assert.equal(tokens["--aidex-color-danger"], used);
    const [red, green, blue] = parseHex(used)!;
    assert.ok(red > green && red > blue && luminance(parseHex(used)!) > luminance(parseHex(BUILT_IN_THEMES.dark.colors.danger!)!), used);
    assert.deepEqual(unreadablePairs(names(resolveTheme(file)), "dark"), []);
  });

  describe("a status color that has to get lighter or darker", () => {
    /** A danger is some red and does not look like a success, nor a removed line like an added one. */
    function assertTold(resolved: ResolvedTheme, context: string) {
      const { tokens, base } = resolved;
      const [danger, success] = [tokens["--aidex-color-danger"], tokens["--aidex-color-success"]];
      const [red, green, blue] = parseHex(danger)!;
      assert.ok(red > green && red > blue && chroma(danger) > 0.05 && chroma(success) > 0.05, `${danger} ${success} ${context}`);
      assert.ok(difference(success, danger) > 0.1, `${danger} ${success} ${context}`);
      const [added, removed] = [tokens["--aidex-color-diff-addition-bg"], tokens["--aidex-color-diff-deletion-bg"]];
      assert.ok(difference(added, removed) > 0.008 && added !== tokens["--aidex-color-diff-bg"], `${added} ${removed} ${context}`);
      assert.deepEqual(unreadablePairs(names(resolved), base), [], context);
    }

    test("keeps its hue with the colors of common themes", () => {
      const palettes: [ThemeBase, ThemeColors, terminal?: Theme["terminal"]][] = [
        ["dark", { background: "#282a36", foreground: "#f8f8f2", surface: "#21222c", surfaceHover: "#44475a", success: "#50fa7b", danger: "#ff5555", diffRemoved: "#ff5555" }],
        ["dark", { background: "#272822", foreground: "#f8f8f2", surface: "#1e1f1c", surfaceHover: "#49483e", success: "#a6e22e", danger: "#f92672", diffRemoved: "#f92672" }],
        // The hover surface leaves room for nothing but white, so it is what has to change.
        ["dark", { background: "#27212e", foreground: "#ffffff", surfaceHover: "#5c5565", danger: "#ff3e7b", diffAdded: "#40b4c4", diffRemoved: "#b381c5" }, { red: "#ff3e7b", green: "#40b4c4" }],
        ["light", { background: "#ffffff", foreground: "#000000", surfaceStrong: "#5899c5", success: "#ecb22e", diffAdded: "#ecb22e", diffRemoved: "#ffffff" }],
      ];
      for (const [base, colors, terminal] of palettes) {
        const resolved = resolveTheme(theme(base, colors, terminal ? { terminal } : {}));
        const context = colors.background;
        // Text and the page are what makes a theme; no status color is worth another one.
        assert.equal(resolved.tokens["--aidex-color-bg"], colors.background, context);
        assert.equal(resolved.tokens["--aidex-color-text"], colors.foreground, context);
        assert.ok(difference(resolved.tokens["--aidex-color-danger"], colors.foreground) > 0.05, context);
        assertTold(resolved, context);
      }
      // Two of them keep the hover surface too.
      for (const [base, colors] of palettes.slice(0, 2)) {
        assert.equal(resolveTheme(theme(base, colors)).tokens["--aidex-color-surface-hover"], colors.surfaceHover);
      }
    });

    test("does not take the text color away from a theme with little contrast", () => {
      for (const [base, background, foreground] of [["dark", "#002b36", "#839496"], ["dark", "#1f1f1f", "#888888"], ["light", "#fdf6e3", "#5f747c"]] as const) {
        const resolved = resolveTheme(theme(base, { background, foreground }));
        assert.equal(resolved.tokens["--aidex-color-text"], foreground);
        assertTold(resolved, foreground);
      }
    });

    test("keeps a hue in any theme", () => {
      const random = seeded(35);
      for (let round = 0; round < 200; round++) {
        const file = randomTheme(random);
        // A theme may say that all of them are gray. What is left to the engine may not be.
        const { success, warning, danger, diffAdded, diffRemoved, ...colors } = file.colors;
        const resolved = resolveTheme({ ...file, colors, terminal: undefined } as Theme);
        assertTold(resolved, JSON.stringify(colors));
        for (const key of ["red", "green", "yellow", "blue", "magenta", "cyan"] as const) {
          assert.ok(chroma(resolved.terminal[key]) > 0.04, `${key} ${resolved.terminal[key]} ${JSON.stringify(colors)}`);
        }
      }
    });
  });

  test("unreadable text falls back before the background does", () => {
    const paper = resolveTheme(theme("light", { background: "#fdf6e3", foreground: "#93a1a1" }));
    assert.equal(paper.tokens["--aidex-color-bg"], "#fdf6e3");
    assert.equal(paper.tokens["--aidex-color-text"], BUILT_IN_THEMES.light.colors.foreground);
    // No text reads well on a middle gray, with the tints and fills the app puts over it.
    const gray = resolveTheme(theme("dark", { background: "#808080", foreground: "#ffffff" }));
    assert.equal(gray.tokens["--aidex-color-bg"], BUILT_IN_THEMES.dark.colors.background);
    assert.equal(gray.tokens["--aidex-color-text"], "#ffffff");
  });

  test("every pair of any theme reads, and every replacement is reported", () => {
    const random = seeded(30);
    for (let round = 0; round < 200; round++) {
      const file = randomTheme(random);
      const context = JSON.stringify(file);
      const resolved = resolveTheme(file);
      assert.deepEqual(unreadablePairs(names(resolved), file.base), [], context);
      const reported = new Set(resolved.adjustments.map(({ path }) => path));
      for (const [key, color] of Object.entries(file.colors)) {
        const used = resolved.tokens[THEME_COLOR_TOKENS[key as keyof typeof THEME_COLOR_TOKENS]];
        assert.equal(used !== color, reported.has(`colors.${key}`), `${key} ${context}`);
      }
    }
  });
});

describe("the user's accent", () => {
  test("replaces the accent of the theme and everything made from it", () => {
    const file = theme("dark", { background: "#101418", foreground: "#e6e9ee", accent: "#ffcc66", onAccent: "#20160a" });
    const own = resolveTheme(file, { accent: "#5b1030" });
    const plain = resolveTheme({ ...file, colors: { ...file.colors, accent: "#5b1030", onAccent: undefined } } as Theme);
    assert.deepEqual(own.tokens, plain.tokens);
    assert.equal(own.tokens["--aidex-color-on-accent"], "#ffffff");
    assert.deepEqual(own.adjustments, []);
    assert.deepEqual(resolveTheme(file, { accent: "url(x)" }), resolveTheme(file));
  });

  test("reads in any theme, whatever it is", () => {
    const random = seeded(31);
    for (let round = 0; round < 100; round++) {
      const file = randomTheme(random);
      const accent = randomHex(random);
      const resolved = resolveTheme(file, { accent });
      assert.equal(resolved.tokens["--aidex-color-accent"], accent);
      assert.deepEqual(unreadablePairs(names(resolved), file.base), [], `${accent} ${JSON.stringify(file)}`);
    }
    for (let gray = 0; gray < 256; gray++) {
      const accent = toHex([gray, gray, gray, 1]);
      for (const base of BASES) {
        assert.deepEqual(tooClose(names(resolveTheme(BUILT_IN_THEMES[base], { accent })), base, onAccentFill), [], `${base} ${accent}`);
      }
    }
  });
});

describe("terminal palette", () => {
  test("a theme's own colors are used, in the names xterm has", () => {
    const { terminal, adjustments } = resolveTheme(
      theme("light", { background: "#ffffff", foreground: "#202428" }, {
        terminal: { background: "#1e1e2e", foreground: "#cdd6f4", cursor: "#f5e0dc", selection: "#45475a", black: "#11111b", brightRed: "#f38ba8" },
      }),
    );
    assert.deepEqual(adjustments, []);
    const { background, foreground, cursor, cursorAccent, selectionBackground, black, brightRed } = terminal;
    assert.deepEqual(
      { background, foreground, cursor, cursorAccent, selectionBackground, black, brightRed },
      { background: "#1e1e2e", foreground: "#cdd6f4", cursor: "#f5e0dc", cursorAccent: "#1e1e2e", selectionBackground: "#45475a", black: "#11111b", brightRed: "#f38ba8" },
    );
    // A dark terminal in a light theme gets light text colors, not the dark ones of the app.
    assert.ok(luminance(parseHex(terminal.white)!) > 0.4);
  });

  test("text, colors, cursor and selection read in any theme", () => {
    const random = seeded(32);
    for (let round = 0; round < 200; round++) {
      const file = randomTheme(random);
      const { terminal } = resolveTheme(file);
      const context = JSON.stringify(file);
      const dark = luminance(parseHex(terminal.background)!) < luminance(parseHex(terminal.foreground)!);
      for (const key of ["foreground", ...ANSI_COLOR_KEYS] as const) {
        if (dark ? key === "black" : key === "white" || key === "brightWhite") continue;
        assert.ok(ratio(terminal[key], terminal.background) >= 4.5, `${key} ${context}`);
      }
      assert.ok(ratio(terminal.foreground, terminal.selectionBackground) >= 4.5, context);
      assert.ok(ratio(terminal.cursor, terminal.background) >= 3, context);
    }
  });
});

describe("code theme", () => {
  /** Code blocks, their fill in the dark theme, and changed lines. */
  function grounds({ base, tokens }: ResolvedTheme): Rgba[] {
    const at = (name: string) => resolveColor(name, names({ tokens } as ResolvedTheme));
    const plain = [at("var(--aidex-color-surface)"), at("var(--aidex-color-bg)")];
    const field = at("color-mix(in srgb, var(--aidex-color-border-strong) 30%, transparent)");
    return [
      ...plain,
      ...(base === "dark" ? plain.map((ground) => composite(field, ground)) : []),
      at("var(--aidex-color-diff-addition-bg)"),
      at("var(--aidex-color-diff-deletion-bg)"),
    ];
  }

  test("a theme's own rules keep their order, scopes and styles", () => {
    const { code, adjustments } = resolveTheme(
      theme("dark", { background: "#101418", foreground: "#e6e9ee" }, {
        tokenColors: [
          { scope: ["comment"], settings: { foreground: "#a9b4c2", fontStyle: "italic" } },
          { scope: ["emphasis"], settings: { fontStyle: "" } },
          { scope: ["comment.line", "string"], settings: { foreground: "#ffd18a" } },
        ],
      }),
    );
    assert.deepEqual(adjustments, []);
    assert.deepEqual(code.settings, [
      { settings: { foreground: "#e6e9ee" } },
      { scope: ["comment"], settings: { foreground: "#a9b4c2", fontStyle: "italic" } },
      { scope: ["emphasis"], settings: { fontStyle: "" } },
      { scope: ["comment.line", "string"], settings: { foreground: "#ffd18a" } },
    ]);
  });

  test("a rule that is hard to read gets the built-in color for that kind of code", () => {
    const { code, adjustments } = resolveTheme(
      theme("dark", { background: "#101418", foreground: "#e6e9ee" }, {
        tokenColors: [
          { scope: ["source.css comment.block"], settings: { foreground: "#333a44", fontStyle: "italic" } },
          { scope: ["made.up"], settings: { foreground: "#333a44" } },
        ],
      }),
    );
    const muted = BUILT_IN_THEMES.dark.colors.foregroundMuted;
    assert.deepEqual(code.settings[1], { scope: ["source.css comment.block"], settings: { foreground: muted, fontStyle: "italic" } });
    assert.equal(code.settings[2].settings.foreground, "#e6e9ee");
    assert.deepEqual(adjustments.map(({ path, used }) => [path, used]), [
      ["tokenColors[0].settings.foreground", muted],
      ["tokenColors[1].settings.foreground", "#e6e9ee"],
    ]);
  });

  test("every rule reads on code blocks and changed lines in any theme", () => {
    const random = seeded(33);
    for (let round = 0; round < 100; round++) {
      const file = randomTheme(random);
      const resolved = resolveTheme(file);
      for (const ground of grounds(resolved)) {
        for (const { settings } of resolved.code.settings) {
          assert.ok(contrastRatio(parseHex(settings.foreground!)!, ground) >= 4.5, `${settings.foreground} ${toHex(ground)} ${JSON.stringify(file)}`);
        }
      }
    }
  });

  test("Shiki colors code with it, and the name changes with the colors", async () => {
    const { createHighlighterCore } = await import("shiki/core");
    const { createJavaScriptRegexEngine } = await import("shiki/engine/javascript");
    const { code } = resolveTheme(BUILT_IN_THEMES.dark);
    const shiki = await createHighlighterCore({
      themes: [code],
      langs: [import("shiki/langs/typescript.mjs")],
      engine: createJavaScriptRegexEngine({ forgiving: true }),
    });
    // The first line compiles the grammar, which takes longer than the time limit on a slow machine.
    // The comment is not a `//` one, because Bun's regular expressions miss those in this grammar.
    const options = { lang: "typescript", theme: code.name, tokenizeTimeLimit: 0 };
    const line = shiki.codeToTokensBase('const answer = "42"; /* why */', options)[0];
    const colorOf = (text: string) => line.find(({ content }) => content.includes(text))?.color?.toLowerCase();
    const group = (scope: string) => code.settings.find((rule) => rule.scope?.includes(scope))?.settings.foreground;
    assert.equal(colorOf("const"), group("storage"));
    assert.equal(colorOf("42"), group("string"));
    assert.equal(colorOf("why"), group("comment"));
    assert.equal(shiki.getTheme(code.name).bg, BUILT_IN_THEMES.dark.colors.surface);
    shiki.dispose();

    assert.equal(resolveTheme(BUILT_IN_THEMES.dark).code.name, code.name);
    const edited = resolveTheme({ ...BUILT_IN_THEMES.dark, terminal: { magenta: "#ffb0ff" } }).code;
    assert.notEqual(edited.name, code.name);
  });
});

/** What a hostile file might put anywhere a value goes. */
const HOSTILE: readonly unknown[] = [
  "url(https://example.test/x)", "url(#x)", "var(--aidex-color-bg)", "env(x)", "attr(href)", "Canvas", "ButtonText", "currentColor", "transparent",
  "red;}body{display:none", "#fff;--x:url(y)", "#fff/**/", "#fff !important", "expression(alert(1))", "javascript:alert(1)", "</style><script>", "\\23 fff",
  "#12345", "#ffffff00", "rgb(0 0 0 / 0)", "", " ", "\u0000", "__proto__", null, true, 0, -1, 1e309, [], {}, [["#ffffff"]], { toString: "#ffffff" },
];
const STRANGE_KEYS = ["__proto__", "constructor", "toString", "--aidex-font-sans", "--aidex-color-bg", "css", "background-image", "url(x)", "editor.background", "\u202e"];

describe("what a theme can emit", () => {
  test("no accepted theme emits anything except color values for known tokens", () => {
    const random = seeded(34);
    const known = new Set([...stylesheet("light").keys()].filter((name) => /^--aidex-(color|chart)-/.test(name)));
    const isColor = (value: unknown) => typeof value === "string" && /^#[0-9a-f]{6}(?:[0-9a-f]{2})?$/.test(value);
    let accepted = 0;
    let refused = 0;
    for (let round = 0; round < 1000; round++) {
      const file = structuredClone(randomTheme(random)) as Record<string, unknown>;
      // Up to three hostile changes, anywhere in the file. With none the file stays a good one.
      for (let changes = Math.floor(random() * 4); changes > 0; changes--) {
        const places = [file, file.colors, file.terminal, file.tokenColors, ...(Array.isArray(file.tokenColors) ? file.tokenColors : [])].filter(
          (place): place is Record<string, unknown> => typeof place === "object" && place !== null,
        );
        const place = oneOf(random, places);
        const key = random() < 0.3 ? oneOf(random, STRANGE_KEYS) : (oneOf(random, Object.keys(place)) ?? "x");
        const value = random() < 0.2 ? randomHex(random) : oneOf(random, HOSTILE);
        Object.defineProperty(place, key, { value, configurable: true, enumerable: true, writable: true });
      }
      const result = validateTheme(file);
      if (!result.ok) {
        refused++;
        assert.ok(result.problems.length > 0);
        continue;
      }
      accepted++;
      const resolved = resolveTheme(result.theme);
      const context = JSON.stringify(file);

      const written: [string, string][] = [];
      const style = { setProperty: (name: string, value: string) => written.push([name, value]), removeProperty: () => "" };
      applyTheme(resolved.tokens, { style } as unknown as HTMLElement);
      assert.deepEqual(new Set(written.map(([name]) => name)), known, context);
      for (const [name, value] of written) assert.ok(isColor(value), `${name}: ${value} ${context}`);

      assert.deepEqual(
        Object.keys(resolved.terminal).sort(),
        ["background", "foreground", "cursor", "cursorAccent", "selectionBackground", ...ANSI_COLOR_KEYS].sort(),
      );
      for (const value of Object.values(resolved.terminal)) assert.ok(isColor(value), context);
      for (const [name, value] of Object.entries(resolved.code.colors)) assert.ok(/^(editor|terminal)\.\w+$/.test(name) && isColor(value), context);
      for (const { settings, ...rest } of resolved.code.settings) {
        assert.ok(Object.keys(rest).every((key) => key === "scope") && Object.keys(settings).every((key) => key === "foreground" || key === "fontStyle"));
        assert.ok(settings.foreground === undefined || isColor(settings.foreground), context);
        assert.match(settings.fontStyle ?? "", /^(?:(?:italic|bold|underline|strikethrough) ?)*$/);
      }
      assert.match(resolved.code.name, /^[a-z0-9-]+$/);
    }
    // Both ways are exercised, not only one.
    assert.ok(accepted > 200 && refused > 200, `${accepted} accepted, ${refused} refused`);
  });

  test("going back to a built-in theme removes every property", () => {
    const properties = new Map<string, string>([["--aidex-text-chat", "14px"]]);
    const style = {
      setProperty: (name: string, value: string) => properties.set(name, value),
      removeProperty: (name: string) => properties.delete(name),
    };
    const root = { style } as unknown as HTMLElement;
    applyTheme(resolveTheme(BUILT_IN_THEMES.light).tokens, root);
    assert.equal(properties.size, THEME_TOKENS.length + 1);
    applyTheme(null, root);
    assert.deepEqual([...properties], [["--aidex-text-chat", "14px"]]);
  });
});
