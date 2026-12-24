import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { toHex } from "../../tokens/contrast";
import { BUILT_IN_THEMES } from "../builtIn";
import { THEME_LIMITS, isObject, parseTheme, serializeTheme, type Theme, type ThemeResult } from "../format";
import { oneOf, seeded } from "../random";
import { resolveTheme } from "../resolve";
import { readCssColor } from "./cssColor";
import { importTheme } from "./importTheme";

const FIXTURES = ["orca", "orca-terminal", "omp", "vscode"] as const;
type Fixture = (typeof FIXTURES)[number];

const text = (name: Fixture) => readFileSync(fileURLToPath(new URL(`fixtures/${name}.json`, import.meta.url)), "utf8");
const imported = (name: Fixture): Theme => accepted(importTheme(text(name), { name: "Night shift.json" }));

function accepted(result: ThemeResult): Theme {
  assert.ok(result.ok, JSON.stringify(result));
  return result.theme;
}

const paths = (file: unknown): string[] => {
  const result = importTheme(JSON.stringify(file));
  return result.ok ? [] : result.problems.map(({ path }) => path);
};

/** Solid, or see-through for the few tokens that tint what is under them. */
const COLOR = /^#[0-9a-f]{6}(?:[0-9a-f]{2})?$/;

/** Everything drawn from a theme is a color, whatever the file it came from had in it. */
function assertOnlyColors(theme: Theme): void {
  const { tokens, terminal, code } = resolveTheme(theme);
  for (const [token, value] of Object.entries(tokens)) assert.match(value, COLOR, token);
  for (const [key, value] of Object.entries(terminal)) assert.match(value, COLOR, key);
  for (const { settings } of code.settings ?? []) {
    if (settings.foreground !== undefined) assert.match(settings.foreground, COLOR);
  }
}

describe("imported themes", () => {
  for (const name of FIXTURES) {
    test(`${name}: becomes a theme that reads back the same and can be drawn`, () => {
      const theme = imported(name);
      assert.deepEqual(accepted(parseTheme(serializeTheme(theme))), theme);
      // The importer also takes what it made, so a theme can be exported and imported again.
      assert.deepEqual(accepted(importTheme(serializeTheme(theme))), theme);
      assertOnlyColors(theme);
    });
  }

  test("Orca: tokens, see-through colors and code colors", () => {
    const theme = imported("orca");
    assert.deepEqual([theme.id, theme.name, theme.base], ["night-shift-json", "Night shift.json", "dark"]);
    const { colors } = theme;
    assert.deepEqual([colors.background, colors.surface, colors.surfaceRaised], ["#14181c", "#191e23", "#1e242a"]);
    assert.deepEqual([colors.accent, colors.onAccent], ["#47d1bf", "#06201c"]);
    // White at 12% on #14181c.
    assert.equal(colors.border, "#313438");
    assert.deepEqual(theme.tokenColors?.[0], {
      scope: ["comment", "punctuation.definition.comment"],
      settings: { foreground: "#9aa7b3", fontStyle: "italic" },
    });
    assert.ok(!serializeTheme(theme).includes("webp"));
  });

  test("Orca: a terminal theme colors the app by its background and text", () => {
    const { base, colors, terminal } = imported("orca-terminal");
    assert.equal(base, "light");
    assert.deepEqual(colors, { background: "#f4f1ea", foreground: "#2b2f33" });
    assert.deepEqual([terminal?.red, terminal?.selection, terminal?.blue], ["#a3243b", "#c9d4cd", undefined]);
  });

  test("OMP: variables, palette numbers and the terminal's colors", () => {
    const { id, name, colors, terminal, tokenColors } = imported("omp");
    assert.deepEqual([id, name], ["tidepool", "tidepool"]);
    assert.deepEqual([colors.background, colors.foreground], ["#12211f", "#e3e9e4"]);
    // `accent` names `highlight`, which names `kelp`.
    assert.equal(colors.accent, "#8fce9c");
    // 117 is step 2, 4, 5 of the color cube.
    assert.equal(colors.link, "#87d7ff");
    assert.deepEqual([terminal?.black, terminal?.red, terminal?.brightWhite], ["#0e1b19", "#ff9f8f", "#ffffff"]);
    const keyword = tokenColors?.find(({ scope }) => scope.includes("keyword"));
    assert.equal(keyword?.settings.foreground, "#c7b4f2");
  });

  test("OMP: a theme with no text color gets the built-in one that reads on its background", () => {
    const text = (pageBg: unknown) => accepted(importTheme(JSON.stringify({ colors: { text: "" }, export: { pageBg } }))).colors.foreground;
    assert.equal(text(234), BUILT_IN_THEMES.dark.colors.foreground);
    assert.equal(text(255), BUILT_IN_THEMES.light.colors.foreground);
  });

  test("VS Code: comments, extra commas, and colors of parts AiDEX does not have", () => {
    const { name, base, colors, terminal, tokenColors } = imported("vscode");
    assert.deepEqual([name, base], ["Paper Lantern", "light"]);
    assert.deepEqual([colors.accent, colors.onAccent, colors.surface], ["#a8431f", "#ffffff", "#f3ede0"]);
    // An invisible or empty color is no color.
    assert.deepEqual([colors.focus, colors.warning], [undefined, undefined]);
    assert.deepEqual([terminal?.red, terminal?.brightRed], ["#a31621", "#8f0f19"]);
    assert.deepEqual(tokenColors?.map(({ scope }) => scope), [
      ["comment", "punctuation.definition.comment"],
      ["string // not a comment", "string"],
      ["keyword"],
    ]);
    // `normal` is no style, so the text is plain.
    assert.equal(tokenColors?.[2].settings.fontStyle, "");
  });

  test("VS Code: the label of a button is not used on another color", () => {
    const colors = { "editor.background": "#101010", "editor.foreground": "#eeeeee", focusBorder: "#3399ff", "button.foreground": "#ffffff" };
    const theme = accepted(importTheme(JSON.stringify({ colors })));
    assert.deepEqual([theme.colors.accent, theme.colors.onAccent], ["#3399ff", undefined]);
  });

  test("VS Code: the text color can come from the rule without a scope", () => {
    const colors = { "editor.background": "#101010" };
    const plain = { settings: { foreground: "#dddddd" } };
    assert.equal(accepted(importTheme(JSON.stringify({ colors, tokenColors: [plain] }))).colors.foreground, "#dddddd");
    assert.deepEqual(paths({ colors, tokenColors: [] }), ['colors["editor.foreground"]']);
  });

  test("the base follows the colors, not the name the file gives it", () => {
    const colors = { "editor.background": "#101010", "editor.foreground": "#eeeeee" };
    assert.equal(accepted(importTheme(JSON.stringify({ type: "light", colors }))).base, "dark");
  });

  test("a name is cut to one visible line, and the id is safe as a file name", () => {
    const named = (name: unknown) => {
      const colors = { "editor.background": "#101010", "editor.foreground": "#eeeeee" };
      const theme = accepted(importTheme(JSON.stringify({ name, colors }), { name: "file" }));
      return [theme.id, theme.name];
    };
    assert.deepEqual(named("  Crème\n Brûlée  "), ["creme-brulee", "Crème Brûlée"]);
    assert.deepEqual(named("a\u202eb\u200b\u0007c"), ["abc", "abc"]);
    assert.deepEqual(named("../../CON"), ["theme-con", "../../CON"]);
    assert.deepEqual(named("夜"), ["theme", "夜"]);
    for (const empty of ["", "\u200b", undefined, 7]) assert.deepEqual(named(empty), ["file", "file"]);
    assert.equal(named("x".repeat(500))[1].length, THEME_LIMITS.nameLength);
  });
});

describe("a file that cannot be imported", () => {
  test("Orca: names the field", () => {
    const base = { base: "dark", tokens: { "--background": "#101010", "--foreground": "#eeeeee" } };
    assert.deepEqual(paths(base), []);
    assert.deepEqual(paths({ ...base, base: "dim", schemaVersion: 2 }), ["schemaVersion", "base"]);
    assert.deepEqual(paths({ ...base, tokens: { "--foreground": "#eee" } }), ['tokens["--background"]']);
    assert.deepEqual(paths({ ...base, tokens: { ...base.tokens, "--background": "#10101080", "--border": "#ffffff20" } }), ['tokens["--background"]']);
    for (const value of ["url(https://example.test/x)", "var(--card)", "Canvas", "currentColor", "oklch(from red l c h)", "rgb(1 2)"]) {
      assert.deepEqual(paths({ ...base, tokens: { ...base.tokens, "--card": value } }), ['tokens["--card"]'], value);
    }
    assert.deepEqual(paths({ schemaVersion: 1, terminal: { background: "#000", red: "red" } }), ["terminal.red"]);
    assert.deepEqual(paths({ schemaVersion: 1, terminal: { background: "#000" } }), ["terminal.foreground"]);
  });

  test("OMP: names the field, or the variable the color comes from", () => {
    const file = (colors: object, vars: object = {}, terminal: object = {}) => ({
      name: "test",
      vars,
      colors,
      terminal: { background: "#101010", foreground: "#eeeeee", ...terminal },
    });
    assert.deepEqual(paths(file({ accent: "#abc" })), []);
    assert.deepEqual(paths(file({ accent: "missing", success: 256, error: -1, muted: 1.5 })), [
      "colors.muted", "colors.accent", "colors.success", "colors.error",
    ]);
    assert.deepEqual(paths(file({ accent: "a" }, { a: "b", b: "a" })), ["vars.b"]);
    assert.deepEqual(paths(file({ accent: "a" }, { a: "#12" })), ["vars.a"]);
    // Names that every object has are not variables.
    assert.deepEqual(paths(file({ accent: "constructor", success: "__proto__" })), ["colors.accent", "colors.success"]);
    assert.deepEqual(paths(file({}, {}, { ansi: ["#000"] })), ["terminal.ansi"]);
    assert.deepEqual(paths(file({}, {}, { ansi: Array(16).fill("url(x)") })).slice(0, 2), ["terminal.ansi[0]", "terminal.ansi[1]"]);
    assert.deepEqual(paths({ colors: { accent: "#abc" } }), ["terminal.background", "terminal.foreground"]);
  });

  test("VS Code: names the field", () => {
    const colors = { "editor.background": "#101010", "editor.foreground": "#eeeeee" };
    assert.deepEqual(paths({ colors: { ...colors, "button.background": "blue" } }), ['colors["button.background"]']);
    assert.deepEqual(paths({ colors: { "editor.foreground": "#eeeeee" } }), ['colors["editor.background"]']);
    assert.deepEqual(paths({ include: "./base.json", colors }), ["include"]);
    assert.deepEqual(paths({ colors, tokenColors: "./code.tmTheme" }), ["tokenColors"]);
    assert.deepEqual(
      paths({
        colors,
        tokenColors: [
          "comment",
          { scope: "comment", settings: { foreground: "var(--x)" } },
          { scope: ["ok", "b\u202ed", 3], settings: { foreground: "#fff" } },
          { scope: "x", settings: { fontStyle: 4 } },
          { scope: "x", settings: "italic" },
        ],
      }),
      [
        "tokenColors[0]",
        "tokenColors[1].settings.foreground",
        "tokenColors[2].scope[1]",
        "tokenColors[2].scope[2]",
        "tokenColors[3].settings.fontStyle",
        "tokenColors[4].settings",
      ],
    );
  });

  test("anything that is not a theme is refused as a whole", () => {
    for (const value of [null, [], 3, "theme", {}, { name: "x" }, { colors: [] }]) assert.deepEqual(paths(value), [""], JSON.stringify(value));
    const result = importTheme("{ // not closed");
    assert.ok(!result.ok);
    assert.deepEqual(result.problems, [{ path: "", message: "The file is not valid JSON." }]);
    assert.ok(!importTheme(`${text("omp")}${" ".repeat(THEME_LIMITS.fileBytes)}`).ok);
  });

  test("a file that would be too large once it is saved is refused, and any other reads back the same", () => {
    // One text with commas takes half the room of the list that is saved.
    const file = (scopes: number) =>
      JSON.stringify({
        colors: { "editor.background": "#101418", "editor.foreground": "#e6e9ee" },
        tokenColors: [{ scope: Array(scopes).fill("a").join(","), settings: { foreground: "#a9b4c2" } }],
      });
    assert.ok(file(100_000).length < THEME_LIMITS.fileBytes);
    // Not `deepEqual` on themes of this size: when they differ, describing how takes more memory than there is.
    const refused = importTheme(file(100_000));
    assert.ok(!refused.ok, "accepted");
    assert.deepEqual(refused.problems, [{ path: "", message: "The theme is larger than 256 KB once it is saved." }]);
    const saved = JSON.stringify(accepted(importTheme(file(60_000))));
    assert.ok(saved.length > THEME_LIMITS.fileBytes * 0.9);
    assert.ok(JSON.stringify(accepted(parseTheme(serializeTheme(JSON.parse(saved))))) === saved, "reads back differently");
  });

  test("a file made to be slow is read or refused at once", () => {
    const fill = (piece: string) => piece.repeat(Math.floor((THEME_LIMITS.fileBytes - 8) / piece.length));
    const started = performance.now();
    for (const hostile of [`${fill('\\"')}\\`, `"${fill('\\"')}\\`, fill("/*"), fill("/"), fill('"'), fill("["), fill(", "), `[1,${fill(" ")}`]) {
      assert.ok(!importTheme(hostile).ok);
    }
    // Each takes milliseconds; the limit is far off so that a busy machine does not matter.
    assert.ok(performance.now() - started < 4000);
  });
});

describe("one changed field", () => {
  const HOSTILE: readonly unknown[] = [
    "url(https://example.test/x)", "var(--aidex-color-bg)", "red;}body{display:none", "Canvas", "expression(1)", "</style>",
    "#12345", "", null, true, -1, 300, [], {}, ["#fff"], { foreground: "url(x)" }, "\u202e#fff",
  ];

  /** The path of every value in a file, as the problems write it. */
  function fields(value: unknown, path = ""): { path: string; set: (next: unknown) => void }[] {
    if (typeof value !== "object" || value === null) return [];
    return Object.keys(value).flatMap((key) => {
      const word = /^[A-Za-z_$][\w$]*$/.test(key);
      const at = Array.isArray(value) ? `${path}[${key}]` : word ? (path ? `${path}.${key}` : key) : `${path}["${key}"]`;
      const holder = value as Record<string, unknown>;
      return [{ path: at, set: (next: unknown) => void (holder[key] = next) }, ...fields(holder[key], at)];
    });
  }

  const requiredPath = /^(tokens\["--(back|fore)ground"\]|terminal\.(back|fore)ground|colors\["editor\.(back|fore)ground"\])$/;

  for (const name of FIXTURES) {
    test(`${name}: still gives only colors, or a problem at that field`, () => {
      const random = seeded(FIXTURES.indexOf(name) + 1);
      // JSON without comments, so that it can be changed and written again.
      const source = name === "vscode" ? JSON.stringify(vscodeFile()) : text(name);
      let refusals = 0;
      for (let round = 0; round < 300; round += 1) {
        const file: unknown = JSON.parse(source);
        const field = oneOf(random, fields(file));
        const value = oneOf(random, HOSTILE);
        field.set(value);
        const result = importTheme(JSON.stringify(file));
        const what = `${field.path} = ${JSON.stringify(value)}`;
        if (result.ok) {
          assertOnlyColors(result.theme);
          assert.deepEqual(accepted(parseTheme(serializeTheme(result.theme))), result.theme, what);
          continue;
        }
        refusals += 1;
        for (const { path } of result.problems) {
          // Without its colors a file is no theme, or lacks a required one. Without vars, their names mean nothing.
          const follows = path === "" || requiredPath.test(path) || field.path === "vars";
          assert.ok(path.startsWith(field.path) || follows, `${what} was reported at ${path}`);
        }
      }
      assert.ok(refusals > 30, String(refusals));
    });
  }

  function vscodeFile(): unknown {
    const theme = imported("vscode");
    const file = {
      name: theme.name,
      colors: { "editor.background": "#fbf7ef", "editor.foreground": "#2d2a26", "button.background": "#a8431f", "terminal.ansiRed": "#a31621" },
      tokenColors: theme.tokenColors,
    };
    assert.ok(isObject(file));
    return file;
  }
});

describe("CSS colors of an Orca theme", () => {
  const read = (value: string) => {
    const color = readCssColor(value);
    return color && toHex(color);
  };

  test("are the colors a browser draws", () => {
    const known: Record<string, string> = {
      "rgb(255, 0, 128)": "#ff0080", "rgb(50% 0% 100%)": "#8000ff", "RGB(300 -5 0)": "#ff0000",
      "hsl(210 40% 98%)": "#f8fafc", "hsl(0.5turn, 100%, 50%)": "#00ffff", "hsl(-120deg 100% 50%)": "#0000ff",
      "oklch(0.628 0.2577 29.23)": "#ff0000", "oklch(14.5% 0 0)": "#0a0a0a", "oklch(0.985 0 0)": "#fafafa",
      black: "#000000", " White ": "#ffffff", "#ABC": "#aabbcc",
    };
    for (const [value, hex] of Object.entries(known)) assert.equal(read(value), hex, value);
    assert.equal(readCssColor("rgb(0 0 0 / 25%)")?.[3], 0.25);
    assert.equal(readCssColor("rgba(0, 0, 0, 0.5)")?.[3], 0.5);
  });

  test("are numbers and nothing else", () => {
    const refused = [
      "red", "transparent", "rgb(var(--x) 0 0)", "rgb(1 2 3 4 5)", "rgb(calc(1) 2 3)", "rgb(1e3 0 0)", "rgb(1 2 none)", "hsl(1 2deg 3)",
      "rgb(0 0 0) url(x)", "lab(50 0 0)", "color(srgb 1 0 0)", "light-dark(#fff, #000)", `rgb(0 0 ${"0".repeat(80)})`, "",
    ];
    for (const value of refused) assert.equal(read(value), null, value);
  });
});
