import { contrastRatio, parseHex, toHex } from "../../tokens/contrast";
import { BUILT_IN_THEMES } from "../builtIn";
import {
  ANSI_COLOR_KEYS,
  HEX_MESSAGE,
  isObject,
  joinPath,
  type HexColor,
  type JsonObject,
  type Problems,
  type ThemeResult,
  type TokenColorRule,
} from "../format";
import { TEXT_CONTRAST, hex } from "../readable";
import { assemble, colorReader, section, themeName } from "./common";

/** The code colors of OMP, and the scopes that Shiki gives the same parts of code. */
const SYNTAX: readonly (readonly [key: string, scope: readonly string[], fontStyle?: string])[] = [
  ["syntaxVariable", ["variable", "meta.definition.variable"]],
  ["syntaxPunctuation", ["punctuation", "meta.brace"]],
  ["syntaxOperator", ["keyword.operator"]],
  ["syntaxKeyword", ["keyword", "storage", "variable.language"]],
  ["syntaxString", ["string", "punctuation.definition.string"]],
  ["syntaxNumber", ["constant.numeric", "constant.language"]],
  ["syntaxFunction", ["entity.name.function", "support.function", "meta.function-call.generic"]],
  ["syntaxType", ["entity.name.type", "entity.name.class", "entity.other.inherited-class", "support.type", "support.class"]],
  ["syntaxComment", ["comment", "punctuation.definition.comment"], "italic"],
  ["mdHeading", ["markup.heading", "entity.name.section"], "bold"],
  ["mdCode", ["markup.inline.raw"]],
  ["mdQuote", ["markup.quote"], "italic"],
  ["mdLink", ["markup.underline.link"]],
  ["toolDiffAdded", ["markup.inserted"]],
  ["toolDiffRemoved", ["markup.deleted"]],
];

/** The first 16 of the 256 terminal colors. A terminal can have others, but a theme file cannot know them. */
const FIRST_COLORS = [
  "#000000", "#800000", "#008000", "#808000", "#000080", "#800080", "#008080", "#c0c0c0",
  "#808080", "#ff0000", "#00ff00", "#ffff00", "#0000ff", "#ff00ff", "#00ffff", "#ffffff",
] as const;

/** One of the 256 terminal colors: the first 16, a 6 × 6 × 6 cube, and 24 grays. */
function terminalColor(index: number): HexColor {
  if (index < 16) return FIRST_COLORS[index];
  if (index >= 232) {
    const gray = 8 + (index - 232) * 10;
    return toHex([gray, gray, gray, 1]);
  }
  const step = (size: number) => [0, 95, 135, 175, 215, 255][Math.floor((index - 16) / size) % 6];
  return toHex([step(36), step(6), step(1), 1]);
}

/**
 * Reads an OMP theme. It styles a terminal interface, so the background is the one its `terminal` names, and the
 * colored borders are left out. A color is a hex value, a name from `vars`, a number from 0 to 255, or an empty
 * text for the color the terminal has anyway.
 */
export function importOmp(file: JsonObject, name: string, problems: Problems): ThemeResult {
  const vars = section(file, "vars", problems);
  const read = colorReader(problems, parseHex, HEX_MESSAGE);

  const color = (path: string, value: unknown, below?: HexColor): HexColor | undefined => {
    const seen = new Set<string>();
    let [at, current] = [path, value];
    while (typeof current === "string" && current !== "" && !current.startsWith("#")) {
      if (seen.has(current) || !Object.hasOwn(vars, current)) {
        const missing = "Names a color that is not in vars.";
        problems.add(at, seen.has(current) ? "These colors only refer to each other." : missing);
        return undefined;
      }
      seen.add(current);
      [at, current] = [joinPath("vars", current), vars[current]];
    }
    if (current === "") return undefined;
    if (typeof current !== "number") return read(at, current, below);
    if (Number.isInteger(current) && current >= 0 && current <= 255) return terminalColor(current);
    problems.add(at, "Use a number from 0 to 255.");
    return undefined;
  };

  const colors = section(file, "colors", problems, true);
  const terminal = section(file, "terminal", problems);
  const page = section(file, "export", problems);
  const background = color("terminal.background", terminal.background) ?? color("export.pageBg", page.pageBg);
  const ofColors = (key: string) => color(joinPath("colors", key), colors[key], background);
  const ofTerminal = (key: string) => color(joinPath("terminal", key), terminal[key], background);
  const plainText = (ground: HexColor) => {
    const [dark, light] = [BUILT_IN_THEMES.dark.colors.foreground, BUILT_IN_THEMES.light.colors.foreground];
    return contrastRatio(hex(dark), hex(ground)) >= TEXT_CONTRAST ? dark : light;
  };
  const foreground = ofTerminal("foreground") ?? ofColors("text") ?? (background && plainText(background));

  const { ansi } = terminal;
  if (ansi !== undefined && !(Array.isArray(ansi) && ansi.length === ANSI_COLOR_KEYS.length)) {
    problems.add("terminal.ansi", `Must be a list of ${ANSI_COLOR_KEYS.length} colors.`);
  }
  const ansiColors = Array.isArray(ansi)
    ? ANSI_COLOR_KEYS.map((key, index) => [key, color(`terminal.ansi[${index}]`, ansi[index], background)])
    : [];

  const rules = SYNTAX.flatMap(([key, scope, fontStyle]): TokenColorRule[] => {
    const used = ofColors(key);
    return used ? [{ scope, settings: { foreground: used, ...(fontStyle ? { fontStyle } : {}) } }] : [];
  });

  return assemble(
    {
      name: themeName(file.name, name),
      background,
      foreground,
      paths: { background: "terminal.background", foreground: "terminal.foreground" },
      colors: {
        surface: ofTerminal("chrome"),
        surfaceRaised: ofTerminal("widget"),
        surfaceHover: ofColors("selectedBg"),
        border: ofColors("borderMuted"),
        foregroundMuted: ofColors("muted"),
        accent: ofColors("accent"),
        link: ofColors("mdLink"),
        success: ofColors("success"),
        warning: ofColors("warning"),
        danger: ofColors("error"),
        diffAdded: ofColors("toolDiffAdded"),
        diffRemoved: ofColors("toolDiffRemoved"),
      },
      rules,
      terminal: isObject(file.terminal) ? { background, foreground, ...Object.fromEntries(ansiColors) } : undefined,
    },
    problems,
  );
}
