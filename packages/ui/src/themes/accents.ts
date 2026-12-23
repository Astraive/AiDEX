import { contrastRatio, mix, parseHex, toHex, type Rgba } from "../tokens/contrast";

/** Accent presets. Each keeps the dark `--aidex-color-on-accent` text of the built-in themes. */
export const accentPresets = [
  { value: "#1a8cff", label: "Electric blue" },
  { value: "#8b7bff", label: "Violet" },
  { value: "#10c77e", label: "Green" },
  { value: "#f2a93b", label: "Amber" },
  { value: "#ff6b8a", label: "Rose" },
  { value: "#2ec5d3", label: "Cyan" },
] as const;

export const DEFAULT_ACCENT = accentPresets[0].value;

/** WCAG AA for text. */
export const TEXT_CONTRAST = 4.5;

const BLACK: Rgba = [0, 0, 0, 1];
const WHITE: Rgba = [255, 255, 255, 1];
/** The built-in `on-accent` first. A few mid-tone accents take neither that nor white, but do take black. */
const ON_ACCENT: readonly Rgba[] = [parseHex("#04111d")!, WHITE, BLACK];

const HOVER_SHARE = 0.75;

/**
 * Hover fill of a control filled with `accent`. It moves away from the text, so hovering never makes the
 * label harder to read: lighter under dark text, as in ../tokens/tokens.css, and darker under light text.
 */
export function accentHover(accent: Rgba, text: Rgba): Rgba {
  const darkText = contrastRatio(text, WHITE) > contrastRatio(text, BLACK);
  return mix(accent, darkText ? WHITE : BLACK, HOVER_SHARE);
}

/** Text that reads on a fill of `accent`, whatever the accent is. */
export function textOnAccent(accent: Rgba): Rgba {
  return ON_ACCENT.find((text) => contrastRatio(text, accent) >= TEXT_CONTRAST) ?? BLACK;
}

/**
 * Applies an accent color to the built-in themes at runtime. Border, tint, ring, focus and accent text derive
 * from `--aidex-color-accent` in tokens.css; the text on accent fills and their hover are chosen here, because
 * a dark accent needs light text. Anything but a hex color counts as the default accent.
 *
 * A theme file has its own accent: give the user's choice to `resolveTheme` instead of calling this.
 */
export function applyAccent(color: string, root: Pick<HTMLElement, "style"> = document.documentElement): void {
  const parsed = parseHex(color);
  const accent = parsed?.[3] === 1 ? parsed : parseHex(DEFAULT_ACCENT)!;
  const text = textOnAccent(accent);
  root.style.setProperty("--aidex-color-accent", toHex(accent));
  root.style.setProperty("--aidex-color-on-accent", toHex(text));
  root.style.setProperty("--aidex-color-accent-hover", toHex(accentHover(accent, text)));
}
