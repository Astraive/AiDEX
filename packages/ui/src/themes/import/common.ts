import { composite, luminance, parseHex, toHex, type Rgba } from "../../tokens/contrast";
import {
  FONT_STYLES,
  HEX_MESSAGE,
  LIST_MESSAGE,
  REQUIRED_MESSAGE,
  SCOPE_MESSAGE,
  THEME_LIMITS,
  isObject,
  isScope,
  isThemeId,
  isThemeName,
  joinPath,
  validateTheme,
  type HexColor,
  type JsonObject,
  type Problems,
  type TerminalColors,
  type ThemeColors,
  type ThemeResult,
  type TokenColorRule,
} from "../format";
import { hex } from "../readable";

/** An importer reads a parsed file. It notes what is wrong with the fields it uses and leaves the others out. */
export type Importer = (file: JsonObject, name: string, problems: Problems) => ThemeResult;

/** Reads the color at a path. Undefined when there is none, which includes one that cannot be seen at all. */
export type ColorReader = (path: string, value: unknown, below?: HexColor) => HexColor | undefined;

/** Themes elsewhere may have see-through colors. They are painted on `below`, and left out when that is missing. */
export function colorReader(
  problems: Problems,
  parse: (text: string) => Rgba | null,
  message = HEX_MESSAGE,
): ColorReader {
  return (path, value, below) => {
    if (value === undefined || value === null) return undefined;
    const color = typeof value === "string" ? parse(value) : null;
    if (!color) problems.add(path, message);
    if (!color || color[3] === 0) return undefined;
    if (color[3] === 1) return toHex(color);
    return below && toHex(composite(color, hex(below)));
  };
}

/** The first of these fields that has a color. */
export function firstColor(
  read: ColorReader,
  source: JsonObject,
  parent: string,
  keys: readonly string[],
  below?: HexColor,
): HexColor | undefined {
  for (const key of keys) {
    const color = read(joinPath(parent, key), source[key], below);
    if (color) return color;
  }
  return undefined;
}

/** The object at a field, or an empty one, with a problem unless the field may be missing. */
export function section(file: JsonObject, key: string, problems: Problems, required = false, parent = ""): JsonObject {
  const value = file[key];
  if (isObject(value)) return value;
  if (value !== undefined || required) problems.add(joinPath(parent, key), "Must be an object.");
  return {};
}

/** The words of a `fontStyle`. Others are left out, as VS Code does, so `normal` makes the text plain. */
function readFontStyle(value: unknown, path: string, problems: Problems): string | undefined {
  if (value === undefined || value === null) return undefined;
  if (typeof value === "string") return FONT_STYLES.filter((style) => value.toLowerCase().split(/\s+/).includes(style)).join(" ");
  problems.add(path, "Must be a text.");
  return undefined;
}

/** Reads the `tokenColors` of VS Code and Orca. `foreground` is the text color, from a rule without a scope. */
export function readRules(
  value: unknown,
  read: ColorReader,
  below: HexColor | undefined,
  problems: Problems,
): { rules: TokenColorRule[]; foreground?: HexColor } {
  const rules: TokenColorRule[] = [];
  let foreground: HexColor | undefined;
  if (value === undefined) return { rules, foreground };
  if (!Array.isArray(value)) {
    const elsewhere = "The code colors are in another file. Import a theme that has them inside.";
    problems.add("tokenColors", typeof value === "string" ? elsewhere : LIST_MESSAGE);
    return { rules, foreground };
  }
  value.forEach((entry: unknown, index) => {
    const path = `tokenColors[${index}]`;
    if (!isObject(entry)) return problems.add(path, "Must be an object.");
    const settings = section(entry, "settings", problems, false, path);
    // Both words are how themes say that a rule has no color of its own.
    const unset = settings.foreground === "" || settings.foreground === "inherit";
    const color = unset ? undefined : read(`${path}.settings.foreground`, settings.foreground, below);
    if (entry.scope === undefined) {
      foreground = color ?? foreground;
      return;
    }
    const scopes = readScopes(entry.scope, `${path}.scope`, problems);
    const fontStyle = readFontStyle(settings.fontStyle, `${path}.settings.fontStyle`, problems);
    if (color === undefined && fontStyle === undefined) return;
    const style = {
      ...(color === undefined ? {} : { foreground: color }),
      ...(fontStyle === undefined ? {} : { fontStyle }),
    };
    for (let start = 0; start < scopes.length; start += THEME_LIMITS.scopesPerRule) {
      rules.push({ scope: scopes.slice(start, start + THEME_LIMITS.scopesPerRule), settings: style });
    }
  });
  return { rules, foreground };
}

/** A list of scopes, or one text with commas between them. */
function readScopes(value: unknown, path: string, problems: Problems): string[] {
  const list: unknown[] = typeof value === "string" ? value.split(",") : Array.isArray(value) ? value : [value];
  return list.flatMap((scope, index) => {
    const text = typeof scope === "string" ? scope.trim().replace(/\s+/g, " ") : null;
    if (text === "") return [];
    if (text !== null && isScope(text)) return [text];
    problems.add(Array.isArray(value) ? `${path}[${index}]` : path, SCOPE_MESSAGE);
    return [];
  });
}

/** Characters that cannot be seen, or that turn the reading direction around. */
const HIDDEN = /[\p{Cc}\p{Cf}\p{Cs}\p{Default_Ignorable_Code_Point}]/gu;

/** The first of these names that is still one after it is cut to a line of visible characters. */
export function themeName(...candidates: unknown[]): string {
  for (const candidate of candidates) {
    if (typeof candidate !== "string") continue;
    const letters = [...candidate.slice(0, 1024).normalize("NFC").replace(/\s+/g, " ").replace(HIDDEN, "").trim()];
    while (letters.join("").length > THEME_LIMITS.nameLength) letters.pop();
    const name = letters.join("").trim();
    if (isThemeName(name)) return name;
  }
  return "Imported theme";
}

/** An id made from the name. Another theme may have the same one, which is for the caller to settle. */
export function themeId(name: string): string {
  const words = name.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase().replace(/[^a-z0-9]+/g, "-");
  const id = words.slice(0, 64).replace(/^-|-$/g, "");
  return isThemeId(id) ? id : `theme${id && `-${id}`}`;
}

type Parts = {
  name: string;
  background: HexColor | undefined;
  foreground: HexColor | undefined;
  /** Where the two required colors are in the file. */
  paths: { background: string; foreground: string };
  colors: Partial<Record<keyof ThemeColors, HexColor | undefined>>;
  rules?: readonly TokenColorRule[];
  terminal?: { [Key in keyof TerminalColors]: HexColor | undefined };
};

const withoutGaps = <Colors extends object>(colors: Colors): Colors =>
  Object.fromEntries(Object.entries(colors).filter(([, color]) => color !== undefined)) as Colors;

/** Puts the parts together. The base follows the two colors, whatever the file calls itself. */
export function assemble(parts: Parts, problems: Problems): ThemeResult {
  const { name, background, foreground, paths, colors, rules = [], terminal } = parts;
  if (!problems.failed) {
    if (!background) problems.add(paths.background, "A color without transparency is required.");
    if (!foreground) problems.add(paths.foreground, REQUIRED_MESSAGE);
  }
  if (rules.length > THEME_LIMITS.rules) problems.add("tokenColors", `Has more than ${THEME_LIMITS.rules} rules.`);
  if (problems.failed || !background || !foreground) return { ok: false, problems: problems.list };
  const known = withoutGaps(terminal ?? {});
  return validateTheme({
    schemaVersion: 1,
    id: themeId(name),
    name,
    base: luminance(parseHex(background)!) <= luminance(parseHex(foreground)!) ? "dark" : "light",
    colors: withoutGaps({ ...colors, background, foreground }),
    ...(rules.length > 0 ? { tokenColors: rules } : {}),
    ...(Object.keys(known).length > 0 ? { terminal: known } : {}),
  });
}
