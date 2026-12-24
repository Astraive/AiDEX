import type { ThemeRegistrationRaw } from "shiki/core";
import { toHex, type Rgba } from "../tokens/contrast";
import type { Choose } from "./adjust";
import { ANSI_COLOR_KEYS, type HexColor, type Theme, type ThemeBase, type TokenColorRule } from "./format";
import { TEXT_CONTRAST, hex, lowestContrast, moveLightness, strongest } from "./readable";
import type { ResolvedTheme, ThemeTokens } from "./resolve";
import { GROUND_COLORS, type TerminalPalette } from "./terminal";

/**
 * A theme for Shiki and for the diff library, which uses Shiki too. Both keep a theme by its name for as long
 * as the app runs, so the name changes with the colors.
 */
export type CodeTheme = ThemeRegistrationRaw & {
  name: string;
  type: ThemeBase;
  colors: Record<string, HexColor>;
  settings: { scope?: string[]; settings: TokenColorRule["settings"] }[];
};

type Source = { token: keyof ThemeTokens } | { ansi: keyof TerminalPalette };
type Group = { scopes: readonly string[]; color: Source; fontStyle?: string };

const token = (name: keyof ThemeTokens): Source => ({ token: name });
const ansi = (name: keyof TerminalPalette): Source => ({ ansi: name });

/** The parts of code that get a color of their own in a theme without `tokenColors`. */
const GROUPS: readonly Group[] = [
  { scopes: ["comment", "punctuation.definition.comment", "markup.quote"], color: token("--aidex-color-text-muted"), fontStyle: "italic" },
  { scopes: ["keyword", "storage"], color: ansi("magenta") },
  { scopes: ["keyword.operator", "punctuation", "meta.brace"], color: token("--aidex-color-text-secondary") },
  { scopes: ["string", "punctuation.definition.string", "markup.inline.raw"], color: ansi("green") },
  { scopes: ["string.regexp", "constant.character.escape"], color: ansi("cyan") },
  { scopes: ["constant", "support.constant"], color: ansi("yellow") },
  { scopes: ["entity.name.function", "support.function", "meta.function-call.generic"], color: ansi("blue") },
  { scopes: ["entity.name", "entity.other.inherited-class", "support.type", "support.class"], color: ansi("cyan") },
  { scopes: ["entity.other.attribute-name", "support.type.property-name"], color: ansi("blue") },
  { scopes: ["entity.name.tag"], color: ansi("red") },
  { scopes: ["variable", "meta.definition.variable"], color: token("--aidex-color-text") },
  { scopes: ["variable.language"], color: ansi("magenta") },
  { scopes: ["markup.heading", "entity.name.section"], color: ansi("blue"), fontStyle: "bold" },
  { scopes: ["markup.bold"], color: token("--aidex-color-text"), fontStyle: "bold" },
  { scopes: ["markup.italic"], color: token("--aidex-color-text"), fontStyle: "italic" },
  { scopes: ["markup.underline.link", "string.other.link"], color: token("--aidex-color-link") },
  { scopes: ["markup.inserted"], color: token("--aidex-color-diff-addition") },
  { scopes: ["markup.deleted"], color: token("--aidex-color-diff-deletion") },
  { scopes: ["markup.changed", "meta.diff.range"], color: token("--aidex-color-diff-modified") },
  { scopes: ["invalid"], color: token("--aidex-color-danger") },
];

/** The group a scope belongs to: the one with the longest matching name, as in TextMate. */
function groupOf(rule: TokenColorRule): Group | undefined {
  // `source.css keyword - string` colors the keyword.
  const name = rule.scope[0].split(/\s+-|,/)[0].trim().split(/\s+/).at(-1) ?? "";
  let found: Group | undefined;
  let length = 0;
  for (const group of GROUPS) {
    for (const scope of group.scopes) {
      if (scope.length > length && (name === scope || name.startsWith(`${scope}.`))) [found, length] = [group, scope.length];
    }
  }
  return found;
}

/** FNV-1a, enough to tell the versions of one theme apart. */
function revision(text: string): string {
  let hash = 0x811c9dc5;
  for (let index = 0; index < text.length; index++) hash = Math.imul(hash ^ text.charCodeAt(index), 0x01000193);
  return (hash >>> 0).toString(36);
}

/** The code colors of a theme: its own `tokenColors`, or colors from the rest of the theme. */
export function resolveCode(
  theme: Theme,
  tokens: ThemeTokens,
  terminal: TerminalPalette,
  grounds: readonly Rgba[],
  choose: Choose,
  resolvedBuiltIn: (base: ThemeBase) => ResolvedTheme,
): CodeTheme {
  const { base } = theme;
  const measure = (color: Rgba) => lowestContrast(color, grounds);
  const readable = (color: Rgba) => moveLightness(color, strongest(base), (moved) => measure(moved) >= TEXT_CONTRAST);
  const color = ({ color: source }: Group, from: Pick<ResolvedTheme, "tokens" | "terminal">) =>
    hex("token" in source ? from.tokens[source.token] : from.terminal[source.ansi]);
  const text = hex(tokens["--aidex-color-text"]);
  const derived = (group: Group | undefined) => (group ? readable(color(group, { tokens, terminal })) : text);

  const rules: CodeTheme["settings"] = theme.tokenColors
    ? theme.tokenColors.map((rule, index) => {
        const { foreground, fontStyle } = rule.settings;
        const group = groupOf(rule);
        const used =
          foreground === undefined
            ? undefined
            : choose(`tokenColors[${index}].settings.foreground`, foreground, {
                measure,
                builtIn: () => (group ? color(group, resolvedBuiltIn(base)) : text),
                derive: () => derived(group),
              });
        return {
          scope: [...rule.scope],
          settings: { ...(used ? { foreground: toHex(used) } : {}), ...(fontStyle === undefined ? {} : { fontStyle }) },
        };
      })
    : GROUPS.map((group) => ({
        scope: [...group.scopes],
        settings: { foreground: toHex(derived(group)), ...(group.fontStyle ? { fontStyle: group.fontStyle } : {}) },
      }));

  const colors: Record<string, HexColor> = {
    "editor.background": tokens["--aidex-color-surface"],
    "editor.foreground": toHex(text),
  };
  // Shiki draws terminal output with these.
  for (const key of ANSI_COLOR_KEYS) {
    const name = `terminal.ansi${key[0].toUpperCase()}${key.slice(1)}`;
    colors[name] = GROUND_COLORS[base].includes(key) ? terminal[key] : toHex(readable(hex(terminal[key])));
  }
  const settings = [{ settings: { foreground: toHex(text) } }, ...rules];
  return { name: `${theme.id}-${revision(JSON.stringify([base, colors, settings]))}`, type: base, colors, settings };
}
