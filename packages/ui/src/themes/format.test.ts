import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { THEME_LIMITS, parseTheme, serializeTheme, validateTheme, type Theme, type ThemeResult } from "./format";

const minimal = { schemaVersion: 1, id: "quiet-night", name: "Quiet night", base: "dark", colors: { background: "#101418", foreground: "#e6e9ee" } };

const full = {
  ...minimal,
  colors: { ...minimal.colors, surfaceRaised: "#1b2026", accent: "#6fb1ff", chart6: "#0a0" },
  tokenColors: [
    { scope: "comment", settings: { foreground: "#8899AA", fontStyle: "italic" } },
    { scope: ["keyword", "storage.type - storage.type.function"], settings: { fontStyle: "" } },
  ],
  terminal: { background: "#000", brightBlue: "#88aaff" },
};

const paths = (result: ThemeResult): string[] => (result.ok ? [] : result.problems.map(({ path }) => path));
/** The paths reported for `minimal` with some fields changed. */
const refused = (patch: Record<string, unknown>): string[] => paths(validateTheme({ ...minimal, ...patch }));
const refusedColor = (color: unknown): string[] => refused({ colors: { ...minimal.colors, accent: color } });

describe("theme format", () => {
  test("background and foreground are the only colors a theme needs", () => {
    assert.deepEqual(validateTheme(minimal), { ok: true, theme: minimal });
    assert.deepEqual(refused({ colors: {} }), ["colors.background", "colors.foreground"]);
    assert.deepEqual(refused({ colors: { foreground: "#fff" } }), ["colors.background"]);
  });

  test("colors come out as six lowercase digits and scopes as lists", () => {
    const result = validateTheme(full);
    assert.ok(result.ok);
    assert.equal(result.theme.colors.chart6, "#00aa00");
    assert.deepEqual(result.theme.terminal, { background: "#000000", brightBlue: "#88aaff" });
    assert.deepEqual(result.theme.tokenColors, [
      { scope: ["comment"], settings: { foreground: "#8899aa", fontStyle: "italic" } },
      { scope: ["keyword", "storage.type - storage.type.function"], settings: { fontStyle: "" } },
    ]);
  });

  test("a written theme reads back the same", () => {
    const { theme } = validateTheme(full) as { theme: Theme };
    assert.deepEqual(parseTheme(serializeTheme(theme)), { ok: true, theme });
    assert.deepEqual(parseTheme(`\ufeff${serializeTheme(theme)}`), { ok: true, theme });
  });

  test("only solid hex colors are accepted", () => {
    const others = [
      "url(https://example.test/a.png)", "var(--aidex-color-bg)", "Canvas", "ButtonText", "currentColor", "inherit", "transparent", "red",
      "rgb(1 2 3)", "color-mix(in srgb, red, blue)", "light-dark(#fff, #000)", "#12345", "#gggggg", "#fff;", "#fff}", " #fff", "#fff\n", "", 0xffffff, null, true, ["#fff"], {},
    ];
    for (const value of others) assert.deepEqual(refusedColor(value), ["colors.accent"], JSON.stringify(value));
    for (const value of ["#ffffff80", "#fff8", "#00000000"]) assert.deepEqual(refusedColor(value), ["colors.accent"], value);
    for (const value of ["#fff", "#FFFFFF", "#ffff", "#ffffffff"]) assert.deepEqual(refusedColor(value), [], value);
  });

  test("a wrong value is reported where it is", () => {
    assert.deepEqual(refused({ terminal: { cursor: "url(x)", ansi: [] } }), ["terminal.ansi", "terminal.cursor"]);
    assert.deepEqual(refused({ terminal: [] }), ["terminal"]);
    assert.deepEqual(refused({ tokenColors: "./code.tmTheme" }), ["tokenColors"]);
    assert.deepEqual(
      refused({
        tokenColors: [
          { scope: "comment", settings: { foreground: "var(--x)" } },
          { scope: ["ok", "bad\nscope", 3], settings: { fontStyle: "italic blink" } },
          { scope: [], settings: {} },
          { settings: { foreground: "#fff", background: "#000" } },
        ],
      }),
      [
        "tokenColors[0].settings.foreground",
        "tokenColors[1].scope[1]",
        "tokenColors[1].scope[2]",
        "tokenColors[1].settings.fontStyle",
        "tokenColors[2].scope",
        "tokenColors[2].settings",
        "tokenColors[3].scope",
        "tokenColors[3].settings.background",
      ],
    );
  });

  test("unknown fields are refused, with the key written so that it cannot mislead", () => {
    assert.deepEqual(refused({ css: "body{}" }), ["css"]);
    assert.deepEqual(refused({ colors: { ...minimal.colors, "--aidex-font-sans": "#fff" } }), ['colors["--aidex-font-sans"]']);
    assert.deepEqual(paths(parseTheme(JSON.stringify(minimal).replace("{", '{"__proto__":{"a":1},"a\u202eb":1,'))), ["__proto__", '["a\\u202eb"]']);
  });

  test("the id is a plain file name", () => {
    for (const id of ["../evil", "a/b", "a\\b", "a.b", "", ".", "A", "-a", "a-", "a b", "é", "con", "lpt1", "x".repeat(65), 7]) {
      assert.deepEqual(refused({ id }), ["id"], String(id));
    }
    for (const id of ["a", "a-b", "7", "con-dark", "x".repeat(64)]) assert.deepEqual(refused({ id }), [], id);
  });

  test("the name is one visible line", () => {
    for (const name of ["", " ", " a", "a\nb", "a\u202eb", "a\u200bb", "a\u2003b", "\ud800", "x".repeat(65), 7]) {
      assert.deepEqual(refused({ name }), ["name"], JSON.stringify(name));
    }
    for (const name of ["Rosé Pine", "夜", "Night 🌙"]) assert.deepEqual(refused({ name }), [], name);
  });

  test("the base has to match the colors", () => {
    assert.deepEqual(refused({ base: "light" }), ["base"]);
    assert.deepEqual(refused({ base: "dim" }), ["base"]);
    assert.deepEqual(refused({ colors: { background: "#fff", foreground: "#000" } }), ["base"]);
    assert.deepEqual(refused({ base: "light", colors: { background: "#fff", foreground: "#000" } }), []);
  });

  test("a later version is named as such", () => {
    const result = validateTheme({ ...minimal, schemaVersion: 2 });
    assert.deepEqual(result, { ok: false, problems: [{ path: "schemaVersion", message: "This theme needs a newer version of AiDEX." }] });
    assert.deepEqual(refused({ schemaVersion: "1" }), ["schemaVersion"]);
  });

  test("a file over 256 KB, broken JSON and values that are not themes are refused", () => {
    const text = JSON.stringify(minimal);
    const spaces = " ".repeat(THEME_LIMITS.fileBytes - text.length);
    assert.equal(parseTheme(text + spaces).ok, true);
    assert.equal(parseTheme(`${text}${spaces} `).ok, false);
    // Fewer characters than the limit, but more bytes.
    const wide = parseTheme(JSON.stringify({ ...minimal, name: "é".repeat(THEME_LIMITS.fileBytes / 2) }));
    assert.deepEqual(wide, { ok: false, problems: [{ path: "", message: "The file is larger than 256 KB." }] });
    for (const broken of ["", "{", "null", "[]", '"theme"', "3", "[".repeat(200_000)]) assert.deepEqual(paths(parseTheme(broken)), [""], broken.slice(0, 9));
  });

  test("long lists are refused and a flood of problems is cut", () => {
    const rule = { scope: "a", settings: { foreground: "#fff" } };
    assert.deepEqual(refused({ tokenColors: Array(THEME_LIMITS.rules + 1).fill(rule) }), ["tokenColors"]);
    assert.deepEqual(refused({ tokenColors: [{ ...rule, scope: Array(THEME_LIMITS.scopesPerRule + 1).fill("a") }] }), ["tokenColors[0].scope"]);
    assert.equal(refused(Object.fromEntries(Array.from({ length: 5000 }, (_, n) => [`x${n}`, n]))).length, 20);
  });
});
