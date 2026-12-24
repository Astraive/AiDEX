import type { ITheme } from "@xterm/xterm";
import { contrastRatio, mix, toHex, type Rgba } from "../tokens/contrast";
import type { Choose } from "./adjust";
import { BUILT_IN_THEMES, TERMINAL_HUES } from "./builtIn";
import { ANSI_COLOR_KEYS, type AnsiColorKey, type HexColor, type Theme, type ThemeBase } from "./format";
import { BLACK, GRAPHIC_CONTRAST, HUE_LIMIT, TEXT_CONTRAST, WHITE, hex, lowestContrast, moveLightness, rounded, strongest, strongestMix } from "./readable";
import type { ResolvedTheme, ThemeTokens } from "./resolve";

/** The `theme` option of an xterm terminal. */
export type TerminalPalette = Readonly<
  Record<"background" | "foreground" | "cursor" | "cursorAccent" | "selectionBackground" | AnsiColorKey, HexColor>
>;

/**
 * These are backgrounds as much as text, so a theme keeps its own. Set xterm's `minimumContrastRatio` to
 * `TEXT_CONTRAST` as well: it covers these, and text on colored cells, which no palette can.
 */
export const GROUND_COLORS: Record<ThemeBase, readonly AnsiColorKey[]> = { dark: ["black"], light: ["white", "brightWhite"] };

/** The terminal colors of a theme. Its terminal can be dark in a light theme and the other way around. */
export function resolveTerminal(
  theme: Theme,
  tokens: ThemeTokens,
  choose: Choose,
  resolvedBuiltIn: (base: ThemeBase) => ResolvedTheme,
): TerminalPalette {
  const given = theme.terminal ?? {};
  const appBackground = hex(tokens["--aidex-color-bg"]);
  const baseOf = (ground: Rgba): ThemeBase => (contrastRatio(WHITE, ground) >= contrastRatio(BLACK, ground) ? "dark" : "light");
  const plainText = (ground: Rgba) => hex(BUILT_IN_THEMES[baseOf(ground)].colors.foreground);
  // The built-in terminal is on the app's background, so that is also what a background becomes that leaves no
  // room for readable text and colors.
  const background = choose("terminal.background", given.background, {
    measure: (color) => lowestContrast(color, [plainText(color), HUE_LIMIT[baseOf(color)]]),
    builtIn: () => appBackground,
    derive: () => appBackground,
  });
  const base = baseOf(background);
  const builtIn = () => resolvedBuiltIn(base);
  const app = base === theme.base ? tokens : builtIn().tokens;

  const onTerminal = (color: Rgba) => contrastRatio(color, background);
  const reads = (color: Rgba) => onTerminal(color) >= TEXT_CONTRAST;
  const readable = (color: Rgba) => moveLightness(color, strongest(base), reads);
  const text = hex(app["--aidex-color-text"]);
  const foreground = choose("terminal.foreground", given.foreground, {
    measure: onTerminal,
    builtIn: () => plainText(background),
    derive: () => (reads(text) ? text : plainText(background)),
  });
  const cursor = choose("terminal.cursor", given.cursor, {
    measure: onTerminal,
    minimum: GRAPHIC_CONTRAST,
    builtIn: () => hex(builtIn().terminal.cursor),
    derive: () => foreground,
  });
  const underText = (color: Rgba) => contrastRatio(foreground, color);
  const selection = choose("terminal.selection", given.selection, {
    measure: underText,
    builtIn: () => hex(builtIn().terminal.selectionBackground),
    derive: () => strongestMix(hex(TERMINAL_HUES.blue), background, 0.35, (color) => underText(color) >= TEXT_CONTRAST),
  });

  const muted = hex(app["--aidex-color-text-muted"]);
  const secondary = hex(app["--aidex-color-text-secondary"]);
  const normal: Record<string, Rgba> = {
    black: base === "dark" ? rounded(mix(foreground, background, 0.12)) : foreground,
    red: readable(hex(app["--aidex-color-danger"])),
    green: readable(hex(app["--aidex-color-success"])),
    yellow: readable(hex(app["--aidex-color-warning"])),
    blue: readable(hex(TERMINAL_HUES.blue)),
    magenta: readable(hex(TERMINAL_HUES.magenta)),
    cyan: readable(hex(TERMINAL_HUES.cyan)),
    white: readable(base === "dark" ? secondary : muted),
    brightBlack: readable(muted),
    brightWhite: base === "dark" ? foreground : readable(secondary),
  };
  const derived = (key: AnsiColorKey): Rgba => {
    if (key in normal) return normal[key];
    const plain = key.slice("bright".length).toLowerCase() as AnsiColorKey;
    return readable(rounded(mix(hex(ansi[plain]), strongest(base), 0.75)));
  };
  const ansi = {} as Record<AnsiColorKey, HexColor>;
  for (const key of ANSI_COLOR_KEYS) {
    const color = choose(`terminal.${key}`, given[key], {
      measure: GROUND_COLORS[base].includes(key) ? () => Infinity : onTerminal,
      builtIn: () => hex(builtIn().terminal[key]),
      derive: () => derived(key),
    });
    ansi[key] = toHex(color);
  }

  return {
    background: toHex(background),
    foreground: toHex(foreground),
    cursor: toHex(cursor),
    cursorAccent: toHex(background),
    selectionBackground: toHex(selection),
    ...ansi,
  } satisfies ITheme;
}
