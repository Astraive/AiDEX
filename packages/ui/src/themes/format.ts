import { luminance, parseHex, toHex } from "../tokens/contrast";
import { visibleName } from "../utils/visibleText";

/** The AiDEX theme file: JSON with solid hex colors and nothing else that reaches a stylesheet. */
export type Theme = {
  schemaVersion: 1;
  /** Lowercase letters, digits and dashes. It is safe as a file name on every system. */
  id: string;
  name: string;
  /** The built-in theme that fills in for colors the file cannot supply. */
  base: ThemeBase;
  colors: ThemeColors;
  /** Code colors by TextMate scope, as VS Code writes them. */
  tokenColors?: readonly TokenColorRule[];
  terminal?: TerminalColors;
};

export type ThemeBase = "dark" | "light";
/** `#rrggbb`, lowercase. */
export type HexColor = string;

export type ThemeColors = { background: HexColor; foreground: HexColor } & Partial<Record<ThemeColorKey, HexColor>>;
export type TerminalColors = Partial<Record<TerminalColorKey, HexColor>>;
export type TokenColorRule = {
  scope: readonly string[];
  settings: { foreground?: HexColor; /** Words from `FONT_STYLES`; an empty text resets to plain. */ fontStyle?: string };
};

/** Every color a theme can set, and the token it becomes. All other color tokens derive from these (resolve.ts). */
export const THEME_COLOR_TOKENS = {
  background: "--aidex-color-bg",
  surface: "--aidex-color-surface",
  surfaceRaised: "--aidex-color-surface-raised",
  surfaceHover: "--aidex-color-surface-hover",
  surfaceStrong: "--aidex-color-surface-strong",
  surfaceStronger: "--aidex-color-surface-stronger",
  borderSubtle: "--aidex-color-border-subtle",
  border: "--aidex-color-border",
  borderStrong: "--aidex-color-border-strong",
  foreground: "--aidex-color-text",
  foregroundSecondary: "--aidex-color-text-secondary",
  foregroundMuted: "--aidex-color-text-muted",
  accent: "--aidex-color-accent",
  onAccent: "--aidex-color-on-accent",
  link: "--aidex-color-link",
  focus: "--aidex-color-focus",
  success: "--aidex-color-success",
  warning: "--aidex-color-warning",
  danger: "--aidex-color-danger",
  diffAdded: "--aidex-color-diff-addition",
  diffRemoved: "--aidex-color-diff-deletion",
  diffModified: "--aidex-color-diff-modified",
  chart1: "--aidex-chart-1",
  chart2: "--aidex-chart-2",
  chart3: "--aidex-chart-3",
  chart4: "--aidex-chart-4",
  chart5: "--aidex-chart-5",
  chart6: "--aidex-chart-6",
} as const;

export type ThemeColorKey = keyof typeof THEME_COLOR_TOKENS;
export const THEME_COLOR_KEYS = Object.keys(THEME_COLOR_TOKENS) as ThemeColorKey[];

/** ANSI colors 0 to 15, in order. */
export const ANSI_COLOR_KEYS = [
  "black",
  "red",
  "green",
  "yellow",
  "blue",
  "magenta",
  "cyan",
  "white",
  "brightBlack",
  "brightRed",
  "brightGreen",
  "brightYellow",
  "brightBlue",
  "brightMagenta",
  "brightCyan",
  "brightWhite",
] as const;
export type AnsiColorKey = (typeof ANSI_COLOR_KEYS)[number];

export const TERMINAL_COLOR_KEYS = ["background", "foreground", "cursor", "selection", ...ANSI_COLOR_KEYS] as const;
export type TerminalColorKey = (typeof TERMINAL_COLOR_KEYS)[number];

export const FONT_STYLES: readonly string[] = ["italic", "bold", "underline", "strikethrough"];

export const THEME_LIMITS = {
  fileBytes: 256 * 1024,
  nameLength: 64,
  rules: 2000,
  scopesPerRule: 256,
  /** Themes that color JSON keys by depth spell out every level. */
  scopeLength: 2048,
} as const;

export type ThemeProblem = {
  /** Where in the file, e.g. `colors.background` or `tokenColors[3].settings.foreground`; empty for the whole file. */
  path: string;
  message: string;
};

export type ThemeResult = { ok: true; theme: Theme } | { ok: false; problems: readonly ThemeProblem[] };

/** Collects what is wrong with a file. A hostile file could have a problem per byte, so it keeps the first ones. */
export class Problems {
  static readonly LIMIT = 20;
  readonly list: ThemeProblem[] = [];

  /** Notes a problem once, since a field can be read for more than one color. */
  add(path: string, message: string): void {
    if (this.list.length >= Problems.LIMIT || this.list.some((known) => known.path === path && known.message === message)) return;
    this.list.push({ path, message });
  }

  get failed(): boolean {
    return this.list.length > 0;
  }
}

export type JsonObject = Record<string, unknown>;

export const isObject = (value: unknown): value is JsonObject =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** `parent.key`, or `parent["odd key"]` in plain ASCII, so a key from a file cannot disguise the message around it. */
export function joinPath(parent: string, key: string): string {
  if (/^[A-Za-z_$][\w$]{0,63}$/.test(key)) return parent ? `${parent}.${key}` : key;
  const short = key.length > 64 ? `${key.slice(0, 64)}…` : key;
  const quoted = JSON.stringify(short).replace(/[^\x20-\x7e…]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
  return `${parent}[${quoted}]`;
}

export const HEX_MESSAGE = 'Use a hex color such as "#1a8cff".';
const SOLID_MESSAGE = "Use a solid color, without transparency.";
export const REQUIRED_MESSAGE = "This color is required.";
export const SCOPE_MESSAGE = 'Use a scope such as "comment" or "entity.name.function".';
export const LIST_MESSAGE = "Must be a list.";

/** Reads one solid color, or reports it and returns undefined. */
function solidColor(value: unknown, path: string, problems: Problems): HexColor | undefined {
  const color = typeof value === "string" ? parseHex(value) : null;
  if (color?.[3] === 1) return toHex(color);
  problems.add(path, color ? SOLID_MESSAGE : HEX_MESSAGE);
  return undefined;
}

function onlyKnown(value: JsonObject, known: readonly string[], path: string, problems: Problems): void {
  for (const key of Object.keys(value)) if (!known.includes(key)) problems.add(joinPath(path, key), "Unknown field.");
}

function objectAt(value: unknown, path: string, known: readonly string[], problems: Problems): JsonObject | null {
  if (!isObject(value)) {
    problems.add(path, "Must be an object.");
    return null;
  }
  onlyKnown(value, known, path, problems);
  return value;
}

function colorsAt<Key extends string>(
  value: unknown,
  path: string,
  keys: readonly Key[],
  required: readonly Key[],
  problems: Problems,
): Partial<Record<Key, HexColor>> {
  const colors: Partial<Record<Key, HexColor>> = {};
  const source = objectAt(value, path, keys, problems);
  if (!source) return colors;
  for (const key of keys) {
    if (source[key] === undefined) {
      if (required.includes(key)) problems.add(joinPath(path, key), REQUIRED_MESSAGE);
      continue;
    }
    const color = solidColor(source[key], joinPath(path, key), problems);
    if (color) colors[key] = color;
  }
  return colors;
}

/** Windows keeps these names for devices, whatever the extension, and a drive has to work there too. */
const DEVICE_NAME = /^(?:con|prn|aux|nul|com\d|lpt\d)$/;

export const isThemeId = (value: string): boolean => /^[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?$/.test(value) && !DEVICE_NAME.test(value);

/** One line of characters that can be seen; `\p{Cs}` is half of a character. */
export const isThemeName = (value: string): boolean =>
  value.length > 0 &&
  value.length <= THEME_LIMITS.nameLength &&
  value.trim() === value &&
  !/[\n\r\t\p{Cs}]/u.test(value) &&
  visibleName(value) === value;

function rulesAt(value: unknown, problems: Problems): TokenColorRule[] {
  if (!Array.isArray(value)) {
    problems.add("tokenColors", LIST_MESSAGE);
    return [];
  }
  if (value.length > THEME_LIMITS.rules) {
    problems.add("tokenColors", `Has more than ${THEME_LIMITS.rules} rules.`);
    return [];
  }
  const rules: TokenColorRule[] = [];
  value.forEach((entry: unknown, index) => {
    const path = `tokenColors[${index}]`;
    const rule = objectAt(entry, path, ["scope", "settings"], problems);
    if (!rule) return;
    const scope = scopesAt(rule.scope, `${path}.scope`, problems);
    const source = objectAt(rule.settings, `${path}.settings`, ["foreground", "fontStyle"], problems);
    if (!source) return;
    const settings: TokenColorRule["settings"] = {};
    if (source.foreground !== undefined) settings.foreground = solidColor(source.foreground, `${path}.settings.foreground`, problems);
    if (source.fontStyle !== undefined) {
      const words = typeof source.fontStyle === "string" ? source.fontStyle.split(" ") : [];
      const plain = source.fontStyle === "";
      if (plain || (words.length > 0 && new Set(words).size === words.length && words.every((word) => FONT_STYLES.includes(word)))) {
        settings.fontStyle = words.join(" ");
      } else problems.add(`${path}.settings.fontStyle`, `Use ${FONT_STYLES.join(", ")}, or an empty text.`);
    }
    if (source.foreground === undefined && source.fontStyle === undefined) {
      problems.add(`${path}.settings`, "Set a foreground or a fontStyle.");
    }
    rules.push({ scope, settings });
  });
  return rules;
}

/** A TextMate scope selector: printable ASCII with no space at either end. */
export const isScope = (value: string): boolean =>
  value.length <= THEME_LIMITS.scopeLength && /^[\x21-\x7e](?:[\x20-\x7e]*[\x21-\x7e])?$/.test(value);

function scopesAt(value: unknown, path: string, problems: Problems): string[] {
  const scopes: unknown[] = Array.isArray(value) ? value : [value];
  if (scopes.length === 0 || scopes.length > THEME_LIMITS.scopesPerRule) {
    problems.add(path, `Needs 1 to ${THEME_LIMITS.scopesPerRule} scopes.`);
    return [];
  }
  return scopes.flatMap((scope, index) => {
    if (typeof scope === "string" && isScope(scope)) return [scope];
    problems.add(Array.isArray(value) ? `${path}[${index}]` : path, SCOPE_MESSAGE);
    return [];
  });
}

/**
 * Checks a parsed theme and returns a new one holding only known fields, with every color as `#rrggbb`.
 * Whatever is not a solid hex color is refused, so `url()`, `var()`, system colors and other CSS never get
 * past this point. Colors that are valid but hard to read are not a problem here; `resolveTheme` replaces them.
 */
export function validateTheme(value: unknown): ThemeResult {
  const problems = new Problems();
  const source = objectAt(value, "", ["schemaVersion", "id", "name", "base", "colors", "tokenColors", "terminal"], problems);
  if (!source) return { ok: false, problems: problems.list };

  const { schemaVersion, id, name, base } = source;
  if (schemaVersion !== 1) {
    const newer = typeof schemaVersion === "number" && schemaVersion > 1;
    problems.add("schemaVersion", newer ? "This theme needs a newer version of AiDEX." : "Must be 1.");
  }
  if (typeof id !== "string" || !isThemeId(id)) {
    problems.add("id", "Use 1 to 64 lowercase letters, digits and dashes, such as \"quiet-night\".");
  }
  if (typeof name !== "string" || !isThemeName(name)) {
    problems.add("name", `Use 1 to ${THEME_LIMITS.nameLength} visible characters on one line.`);
  }
  if (base !== "dark" && base !== "light") problems.add("base", 'Must be "dark" or "light".');

  const colors = colorsAt(source.colors, "colors", THEME_COLOR_KEYS, ["background", "foreground"], problems);
  if ((base === "dark" || base === "light") && colors.background && colors.foreground) {
    const [ground, text] = [luminance(parseHex(colors.background)!), luminance(parseHex(colors.foreground)!)];
    if (base === "dark" ? ground > text : ground < text) {
      const actual = base === "dark" ? "light" : "dark";
      problems.add("base", `Must be "${actual}": the background is ${base === "dark" ? "lighter" : "darker"} than the text.`);
    }
  }
  const tokenColors = source.tokenColors === undefined ? undefined : rulesAt(source.tokenColors, problems);
  const terminal = source.terminal === undefined ? undefined : colorsAt(source.terminal, "terminal", TERMINAL_COLOR_KEYS, [], problems);

  if (problems.failed) return { ok: false, problems: problems.list };
  const theme: Theme = {
    schemaVersion: 1,
    id: id as string,
    name: name as string,
    base: base as ThemeBase,
    colors: colors as ThemeColors,
    ...(tokenColors ? { tokenColors } : {}),
    ...(terminal ? { terminal } : {}),
  };
  // The checked form can be longer than the file it came from, and what gets saved has to be readable again.
  if (isTooLarge(JSON.stringify(theme))) {
    problems.add("", `The theme is larger than ${THEME_LIMITS.fileBytes / 1024} KB once it is saved.`);
    return { ok: false, problems: problems.list };
  }
  return { ok: true, theme };
}

/** The first test is cheap and stops a huge text before it is encoded. */
const isTooLarge = (text: string): boolean =>
  text.length > THEME_LIMITS.fileBytes || new TextEncoder().encode(text).length > THEME_LIMITS.fileBytes;

/** Reads JSON of at most 256 KB, with or without a byte order mark, or reports why it cannot. */
export function readThemeJson(text: string, problems: Problems, prepare: (json: string) => string = (json) => json): unknown {
  if (isTooLarge(text)) {
    problems.add("", `The file is larger than ${THEME_LIMITS.fileBytes / 1024} KB.`);
    return undefined;
  }
  try {
    return JSON.parse(prepare(text.replace(/^\ufeff/, "")));
  } catch {
    problems.add("", "The file is not valid JSON.");
    return undefined;
  }
}

/** Reads an AiDEX theme file. */
export function parseTheme(text: string): ThemeResult {
  const problems = new Problems();
  const value = readThemeJson(text, problems);
  return problems.failed ? { ok: false, problems: problems.list } : validateTheme(value);
}

/** The text of a theme file. Reading it back gives the same theme, so one that would indent past the limit stays on one line. */
export function serializeTheme(theme: Theme): string {
  const text = `${JSON.stringify(theme, null, 2)}\n`;
  return isTooLarge(text) ? JSON.stringify(theme) : text;
}
