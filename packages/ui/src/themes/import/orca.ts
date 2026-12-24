import { ANSI_COLOR_KEYS, type Problems, type JsonObject, type ThemeColorKey, type ThemeResult } from "../format";
import { assemble, colorReader, firstColor, readRules, section, themeName, type ColorReader } from "./common";
import { readCssColor } from "./cssColor";

const COLOR_MESSAGE = 'Use a hex color such as "#1a8cff", or rgb(), hsl() or oklch() with plain numbers.';

/** The colors AiDEX has a place for, and the Orca tokens each one comes from, best first. */
const TOKENS: Partial<Record<ThemeColorKey, readonly string[]>> = {
  surface: ["--card"],
  surfaceRaised: ["--popover"],
  surfaceHover: ["--accent"],
  surfaceStrong: ["--secondary", "--muted"],
  border: ["--border"],
  borderStrong: ["--input"],
  foregroundMuted: ["--muted-foreground"],
  accent: ["--primary"],
  onAccent: ["--primary-foreground"],
  link: ["--text-link"],
  focus: ["--ring"],
  diffAdded: ["--diff-added", "--git-decoration-added"],
  diffRemoved: ["--diff-removed", "--git-decoration-deleted"],
  diffModified: ["--git-decoration-modified"],
  chart1: ["--chart-1"],
  chart2: ["--chart-2"],
  chart3: ["--chart-3"],
  chart4: ["--chart-4"],
  chart5: ["--chart-5"],
};

/** Reads an Orca theme for the app, or one for its terminal. Its background image is left out. */
export function importOrca(file: JsonObject, name: string, problems: Problems): ThemeResult {
  if (file.schemaVersion !== undefined && file.schemaVersion !== 1) problems.add("schemaVersion", "Must be 1.");
  const read = colorReader(problems, readCssColor, COLOR_MESSAGE);
  return file.tokens === undefined ? terminalTheme(file, name, read, problems) : appTheme(file, name, read, problems);
}

function appTheme(file: JsonObject, name: string, read: ColorReader, problems: Problems): ThemeResult {
  if (file.base !== "dark" && file.base !== "light") problems.add("base", 'Must be "dark" or "light".');
  const tokens = section(file, "tokens", problems);
  const background = firstColor(read, tokens, "tokens", ["--background"]);
  const foreground = firstColor(read, tokens, "tokens", ["--foreground"], background);
  const colors = Object.entries(TOKENS).map(([key, names]) => [key, firstColor(read, tokens, "tokens", names, background)]);
  return assemble(
    {
      name: themeName(file.name, name),
      background,
      foreground,
      paths: { background: 'tokens["--background"]', foreground: 'tokens["--foreground"]' },
      colors: Object.fromEntries(colors),
      rules: readRules(file.tokenColors, read, background, problems).rules,
    },
    problems,
  );
}

function terminalTheme(file: JsonObject, name: string, read: ColorReader, problems: Problems): ThemeResult {
  const source = section(file, "terminal", problems, true);
  const background = firstColor(read, source, "terminal", ["background"]);
  const color = (key: string) => firstColor(read, source, "terminal", [key], background);
  const foreground = color("foreground");
  return assemble(
    {
      name: themeName(file.name, name),
      background,
      foreground,
      paths: { background: "terminal.background", foreground: "terminal.foreground" },
      colors: {},
      terminal: {
        background,
        foreground,
        cursor: color("cursor"),
        selection: color("selectionBackground"),
        ...Object.fromEntries(ANSI_COLOR_KEYS.map((key) => [key, color(key)])),
      },
    },
    problems,
  );
}
