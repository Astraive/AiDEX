import { contrastRatio, mix, parseHex, toHex, withLightness, type Rgba } from "../tokens/contrast";
import { accentHover, textOnAccent } from "./accents";
import { chooser, type Choice, type ThemeAdjustment } from "./adjust";
import { BUILT_IN_THEMES } from "./builtIn";
import { resolveCode, type CodeTheme } from "./code";
import { THEME_COLOR_TOKENS, type HexColor, type Theme, type ThemeBase, type ThemeColorKey } from "./format";
import {
  BLACK,
  GRAPHIC_CONTRAST,
  HUE_LIMIT,
  TEXT_CONTRAST,
  WHITE,
  hex,
  lowestContrast,
  moveLightness,
  rounded,
  strongest,
  strongestMix,
  tint,
} from "./readable";
import { resolveTerminal, type TerminalPalette } from "./terminal";

/** Tokens that a theme cannot set. They always derive from the ones it can. */
export const DERIVED_TOKENS = [
  "--aidex-color-accent-border",
  "--aidex-color-accent-hover",
  "--aidex-color-accent-soft",
  "--aidex-color-accent-subtle-border",
  "--aidex-color-accent-ring",
  "--aidex-color-accent-text",
  "--aidex-color-shadow",
  "--aidex-color-diff-bg",
  "--aidex-color-diff-addition-bg",
  "--aidex-color-diff-deletion-bg",
  "--aidex-color-diff-addition-emphasis",
  "--aidex-color-diff-deletion-emphasis",
] as const;

export type ThemeToken = (typeof THEME_COLOR_TOKENS)[ThemeColorKey] | (typeof DERIVED_TOKENS)[number];
export const THEME_TOKENS: readonly ThemeToken[] = [...Object.values(THEME_COLOR_TOKENS), ...DERIVED_TOKENS];
/** A value for every color token: `#rrggbb`, or `#rrggbbaa` for the see-through ones. */
export type ThemeTokens = Readonly<Record<ThemeToken, HexColor>>;

/** One theme, ready to draw: the app, code and the terminal all take their colors from the same file. */
export type ResolvedTheme = {
  id: string;
  name: string;
  base: ThemeBase;
  tokens: ThemeTokens;
  code: CodeTheme;
  terminal: TerminalPalette;
  adjustments: readonly ThemeAdjustment[];
};

/** The strongest share of its own color that a status text may have behind it (../tokens/contrast.test.ts). */
const STATUS_TINT = 0.15;

/** How much of its color a changed line takes, and the least of it that still shows on a light surface. */
const ROW_TINT = { dark: 0.12, light: 0.14 } as const;
const FAINT_ROW_TINT = 0.07;

/** How far the first surface is from the background: in dark themes toward the text, in light ones toward white. */
const DARK_SURFACE = 0.012;
const LIGHT_SURFACES = [0.6, 0.7, 0.8, 0.9] as const;

/** How far the other surfaces and the borders are toward the text, measured in the built-in themes. */
const STEPS = {
  dark: { surfaceRaised: 0.045, surfaceHover: 0.07, surfaceStrong: 0.12, surfaceStronger: 0.18, borderSubtle: 0.1, border: 0.16, borderStrong: 0.23 },
  light: { surfaceRaised: 0.03, surfaceHover: 0.065, surfaceStrong: 0.105, surfaceStronger: 0.17, borderSubtle: 0.09, border: 0.21, borderStrong: 0.35 },
} as const;

/** Shares of `border-strong` that fields and code blocks are filled with. The light theme uses fewer. */
const FIELD_FILLS = { dark: [0.2, 0.3, 0.5], light: [0.2] } as const;
/** The share of `surface-hover` that outline buttons take under the pointer. */
const HOVER_FILL = 0.5;

const builtInResolved: Partial<Record<ThemeBase, ResolvedTheme>> = {};
const resolvedBuiltIn = (base: ThemeBase): ResolvedTheme => (builtInResolved[base] ??= resolveTheme(BUILT_IN_THEMES[base]));

const CHARTS = ["chart1", "chart2", "chart3", "chart4", "chart5", "chart6"] as const;

/**
 * Turns a theme into values for every color token, one Shiki theme and one terminal palette.
 *
 * Only the background and the text are needed. A text color under 4.5:1 on any surface it can be on (3:1 for
 * charts and focus rings) falls back to the built-in color, or, where that does not read either, to the nearest
 * lightness that does. So does a surface that has no room for a status color with a visible hue. Whatever the
 * theme says, the result passes the checks of ../tokens/contrast.test.ts.
 *
 * `accent` is the user's own accent color. It replaces the one of the theme.
 */
export function resolveTheme(theme: Theme, { accent: ownAccent }: { accent?: string } = {}): ResolvedTheme {
  const { base, colors } = theme;
  const adjustments: ThemeAdjustment[] = [];
  const choose = chooser(adjustments);
  const extreme = strongest(base);
  const step = STEPS[base];

  /** Takes a color of the theme. Everything else about it is the same for all of them. */
  const pick = (key: ThemeColorKey, measure: Choice["measure"], derive: () => Rgba, minimum = TEXT_CONTRAST): Rgba =>
    choose(`colors.${key}`, colors[key], { measure, minimum, derive, builtIn: () => builtInColor(base, key) });

  // A ground is usable when status text can sit on a tint of itself there and still show its hue. This gives
  // every search below an end.
  const limit = HUE_LIMIT[base];
  const usable = (ground: Rgba) => contrastRatio(limit, tint(limit, STATUS_TINT, ground));
  const background = pick("background", usable, () => builtInColor(base, "background"));
  // A dark status color would gray a light row, so a lighter shade tints it.
  const lightRowShade = (color: Rgba) => withLightness(color, (lightness) => Math.max(lightness, 0.8));
  // On a dark surface a changed line can be tinted with a shade as deep as the text needs. On a light one it is
  // always darker than the surface, so the text needs room for a faint tint. White leaves the most of it.
  const faintRows = (under: Rgba) => (base === "dark" ? [] : [tint(lightRowShade(limit), FAINT_ROW_TINT, under)]);
  const foreground = pick("foreground", (color) => lowestContrast(color, [background, ...faintRows(WHITE)]), () => extreme);
  const readsText = (ground: Rgba) => contrastRatio(foreground, ground) >= TEXT_CONTRAST;

  const groundContrast = (ground: Rgba) => Math.min(contrastRatio(foreground, ground), usable(ground));
  /** For grounds that hold status text, but no tint of it. */
  const fillContrast = (ground: Rgba) => Math.min(contrastRatio(foreground, ground), contrastRatio(limit, ground));
  /** What fields and hovered buttons sit on. Filled with a share of another color, it can read worse than both. */
  const below = [background];
  const hoverFills = (color: Rgba) => below.map((under) => tint(color, HOVER_FILL, under));
  const fieldFills = (color: Rgba, on: readonly Rgba[] = below) =>
    on.flatMap((under) => FIELD_FILLS[base].map((share) => tint(color, share, under)));
  // The last two make sure of the background as a fill, which is what the searches below end at.
  const surfaceContrast = (color: Rgba) =>
    Math.min(...[color, ...hoverFills(color), ...fieldFills(background, [color])].map(groundContrast));
  const towardText = (key: keyof (typeof STEPS)[ThemeBase], passes: (color: Rgba) => boolean) =>
    strongestMix(foreground, background, step[key], passes);
  const ground = (key: "surfaceRaised" | "surfaceHover" | "surfaceStrong" | "surfaceStronger") =>
    pick(key, surfaceContrast, () => towardText(key, (color) => surfaceContrast(color) >= TEXT_CONTRAST));
  /** Diffs are drawn on this one. */
  const diffContrast = (color: Rgba) => Math.min(surfaceContrast(color), lowestContrast(foreground, faintRows(color)));
  const holdsDiffs = (color: Rgba) => diffContrast(color) >= TEXT_CONTRAST;
  const surface = pick("surface", diffContrast, () => {
    if (base === "dark") return strongestMix(foreground, background, DARK_SURFACE, holdsDiffs);
    return LIGHT_SURFACES.map((share) => rounded(mix(WHITE, background, share))).find(holdsDiffs) ?? WHITE;
  });
  below.push(surface);
  const surfaceRaised = ground("surfaceRaised");
  below.push(surfaceRaised);
  const surfaceHover = ground("surfaceHover");
  const surfaceStrong = ground("surfaceStrong");
  const surfaceStronger = ground("surfaceStronger");
  const surfaces = [background, surface, surfaceRaised, surfaceHover, surfaceStrong];

  const anything = () => Infinity;
  const borderSubtle = pick("borderSubtle", anything, () => towardText("borderSubtle", () => true));
  const border = pick("border", anything, () => towardText("border", () => true));
  const fieldContrast = (color: Rgba) => Math.min(...fieldFills(color).map(fillContrast));
  const borderStrong = pick("borderStrong", fieldContrast, () => towardText("borderStrong", (color) => fieldContrast(color) >= TEXT_CONTRAST));

  const own = ownAccent === undefined ? null : parseHex(ownAccent);
  const accent = own?.[3] === 1 ? own : hex(colors.accent ?? BUILT_IN_THEMES[base].colors.accent!);
  const onFill = (text: Rgba) => lowestContrast(text, [accent, rounded(accentHover(accent, text))]);
  // The theme's own `onAccent` was made for the theme's own accent.
  const onAccent = own ? textOnAccent(accent) : pick("onAccent", onFill, () => textOnAccent(accent));
  const accentSoft = strongestMix(accent, background, 0.12, (ground) => fillContrast(ground) >= TEXT_CONTRAST);

  const grounds = [...surfaces, accentSoft, ...hoverFills(surfaceHover), ...fieldFills(borderStrong)];
  const onGrounds = (color: Rgba) => lowestContrast(color, grounds);
  const reads = (color: Rgba) => onGrounds(color) >= TEXT_CONTRAST;
  /** The text color, faded as far as `share` when it still reads. */
  const faded = (share: number, passes: (color: Rgba) => boolean): Rgba => {
    for (let kept = share; kept < 1; kept += 0.02) {
      const color = rounded(mix(foreground, background, kept));
      if (passes(color)) return color;
    }
    return foreground;
  };
  const onEverything = (color: Rgba) => Math.min(onGrounds(color), lowestContrast(color, [surfaceStronger, ...faintRows(surface)]));
  const secondary = pick("foregroundSecondary", onEverything, () => faded(0.8, (color) => onEverything(color) >= TEXT_CONTRAST));
  const muted = pick("foregroundMuted", onGrounds, () => faded(0.66, reads));

  const asText = base === "dark" ? (lightness: number) => Math.max(lightness, 0.74) : (lightness: number) => Math.min(lightness, 0.45);
  const accentText = moveLightness(rounded(withLightness(accent, asText)), extreme, reads);
  const link = pick("link", onGrounds, () => accentText);

  const onTints = (color: Rgba) =>
    Math.min(onGrounds(color), ...surfaces.map((under) => contrastRatio(color, tint(color, STATUS_TINT, under))));
  const readable = (color: Rgba) => moveLightness(color, extreme, (moved) => onTints(moved) >= TEXT_CONTRAST);
  /** A status color the theme leaves out comes from its terminal colors, if it has those. */
  const status = (key: "success" | "warning" | "danger", ansi: "green" | "yellow" | "red") =>
    pick(key, onTints, () => readable(hex(theme.terminal?.[ansi] ?? BUILT_IN_THEMES[base].colors[key]!)));
  const success = status("success", "green");
  const warning = status("warning", "yellow");
  const danger = status("danger", "red");

  const diffAdded = pick("diffAdded", onTints, () => success);
  const diffRemoved = pick("diffRemoved", onTints, () => danger);
  const diffModified = pick("diffModified", onGrounds, () => accentText);
  /** A changed line, and the changed words in it. */
  const diffRow = (color: Rgba) => {
    const readsRow = (mixed: Rgba) => [foreground, secondary, color].every((text) => contrastRatio(text, mixed) >= TEXT_CONTRAST);
    const tinted = (shade: Rgba) => rounded(mix(shade, surface, ROW_TINT[base]));
    const row =
      base === "dark"
        ? tinted(moveLightness(color, BLACK, (shade) => readsRow(tinted(shade))))
        : strongestMix(lightRowShade(color), surface, ROW_TINT[base], readsRow);
    let emphasis: Rgba = [color[0], color[1], color[2], 0];
    for (let share = 30; share > 0; share--) {
      const fill = rounded([color[0], color[1], color[2], share / 100]);
      if (!readsText(tint(fill, 1, row))) continue;
      emphasis = fill;
      break;
    }
    return { row, emphasis };
  };
  const added = diffRow(diffAdded);
  const removed = diffRow(diffRemoved);

  const ring = (color: Rgba) => lowestContrast(color, surfaces);
  const focus = pick(
    "focus",
    ring,
    () => moveLightness(rounded(mix(accent, WHITE, 0.75)), extreme, (color) => ring(color) >= GRAPHIC_CONTRAST),
    GRAPHIC_CONTRAST,
  );
  const onCharts = (color: Rgba) => lowestContrast(color, [background, surface, surfaceRaised, surfaceHover]);
  const [chart1, chart2, chart3, chart4, chart5, chart6] = CHARTS.map((key) =>
    pick(
      key,
      onCharts,
      () => moveLightness(hex(BUILT_IN_THEMES[base].colors[key]!), extreme, (color) => onCharts(color) >= GRAPHIC_CONTRAST),
      GRAPHIC_CONTRAST,
    ),
  );

  const settable = {
    background, surface, surfaceRaised, surfaceHover, surfaceStrong, surfaceStronger, borderSubtle, border, borderStrong,
    foreground, foregroundSecondary: secondary, foregroundMuted: muted, accent, onAccent, link, focus, success, warning, danger,
    diffAdded, diffRemoved, diffModified, chart1, chart2, chart3, chart4, chart5, chart6,
  } satisfies Record<ThemeColorKey, Rgba>;
  const derived = {
    "--aidex-color-accent-border": mix(accent, BLACK, 0.8),
    "--aidex-color-accent-hover": accentHover(accent, onAccent),
    "--aidex-color-accent-soft": accentSoft,
    "--aidex-color-accent-subtle-border": mix(accent, background, 0.4),
    "--aidex-color-accent-ring": [accent[0], accent[1], accent[2], 0.2],
    "--aidex-color-accent-text": accentText,
    "--aidex-color-shadow": base === "dark" ? [background[0], background[1], background[2], 0.72] : [foreground[0], foreground[1], foreground[2], 0.16],
    "--aidex-color-diff-bg": surface,
    "--aidex-color-diff-addition-bg": added.row,
    "--aidex-color-diff-deletion-bg": removed.row,
    "--aidex-color-diff-addition-emphasis": added.emphasis,
    "--aidex-color-diff-deletion-emphasis": removed.emphasis,
  } satisfies Record<(typeof DERIVED_TOKENS)[number], Rgba>;
  const tokens = Object.fromEntries([
    ...Object.entries(settable).map(([key, color]) => [THEME_COLOR_TOKENS[key as ThemeColorKey], toHex(color)]),
    ...Object.entries(derived).map(([token, color]) => [token, toHex(color as Rgba)]),
  ]) as ThemeTokens;

  const terminal = resolveTerminal(theme, tokens, choose, resolvedBuiltIn);
  const codeGrounds = [background, surface, added.row, removed.row];
  if (base === "dark") codeGrounds.push(tint(borderStrong, 0.3, background), tint(borderStrong, 0.3, surface));
  const code = resolveCode(theme, tokens, terminal, codeGrounds, choose, resolvedBuiltIn);
  return { id: theme.id, name: theme.name, base, tokens, code, terminal, adjustments };
}

/** The built-in value of any color a theme can set, including the ones the built-in themes derive. */
function builtInColor(base: ThemeBase, key: ThemeColorKey): Rgba {
  return hex(BUILT_IN_THEMES[base].colors[key] ?? resolvedBuiltIn(base).tokens[THEME_COLOR_TOKENS[key]]);
}
