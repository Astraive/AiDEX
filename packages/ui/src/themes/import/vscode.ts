import { parseHex } from "../../tokens/contrast";
import { ANSI_COLOR_KEYS, type JsonObject, type Problems, type ThemeColorKey, type ThemeResult } from "../format";
import { assemble, colorReader, firstColor, readRules, section, themeName } from "./common";

/** The colors AiDEX has a place for, and the VS Code colors each one comes from, best first. */
const COLORS: Partial<Record<ThemeColorKey, readonly string[]>> = {
  surface: ["sideBar.background"],
  surfaceRaised: ["editorWidget.background", "menu.background", "dropdown.background"],
  surfaceHover: ["list.hoverBackground"],
  surfaceStrong: ["list.inactiveSelectionBackground"],
  border: ["panel.border", "sideBar.border", "editorGroup.border"],
  borderStrong: ["input.border", "dropdown.border"],
  foregroundMuted: ["descriptionForeground"],
  accent: ["button.background", "activityBarBadge.background", "focusBorder"],
  link: ["textLink.foreground"],
  focus: ["focusBorder"],
  success: ["testing.iconPassed", "gitDecoration.addedResourceForeground"],
  warning: ["editorWarning.foreground", "list.warningForeground"],
  danger: ["editorError.foreground", "errorForeground"],
  diffAdded: ["gitDecoration.addedResourceForeground", "gitDecoration.untrackedResourceForeground"],
  diffRemoved: ["gitDecoration.deletedResourceForeground"],
  diffModified: ["gitDecoration.modifiedResourceForeground"],
};

/**
 * Reads a VS Code color theme. See-through colors are painted on the background. Semantic colors are left out,
 * because code here is colored by its grammar alone.
 */
export function importVscode(file: JsonObject, name: string, problems: Problems): ThemeResult {
  if (file.include !== undefined) {
    problems.add("include", "This theme needs another file. Import a theme that is complete by itself.");
  }
  // `default` stands for the color of VS Code itself.
  const own = Object.entries(section(file, "colors", problems, true)).filter(([, color]) => color !== "default");
  const source = Object.fromEntries(own);
  const read = colorReader(problems, parseHex);
  const pick = (keys: readonly string[], below?: string) => firstColor(read, source, "colors", keys, below);

  const background = pick(["editor.background"]);
  const { rules, foreground: plainText } = readRules(file.tokenColors, read, background, problems);
  const foreground = pick(["editor.foreground", "foreground"], background) ?? plainText;
  const colors = Object.entries(COLORS).map(([key, keys]) => [key, pick(keys, background)]);
  // The label belongs to the button, so it is only right when the accent is the button's color.
  const onAccent = pick(["button.background"], background) && pick(["button.foreground"], background);

  const ownBackground = pick(["terminal.background"], background);
  const terminalBackground = ownBackground ?? background;
  const ansiKey = (key: string) => `terminal.ansi${key[0].toUpperCase()}${key.slice(1)}`;
  const ansi = ANSI_COLOR_KEYS.map((key) => [key, pick([ansiKey(key)], terminalBackground)]);
  const terminal = {
    background: ownBackground,
    foreground: pick(["terminal.foreground"], terminalBackground),
    cursor: pick(["terminalCursor.foreground"], terminalBackground),
    selection: pick(["terminal.selectionBackground"], terminalBackground),
    ...Object.fromEntries(ansi),
  };

  return assemble(
    {
      name: themeName(file.name, name),
      background,
      foreground,
      paths: { background: 'colors["editor.background"]', foreground: 'colors["editor.foreground"]' },
      colors: { ...Object.fromEntries(colors), onAccent },
      rules,
      terminal,
    },
    problems,
  );
}
