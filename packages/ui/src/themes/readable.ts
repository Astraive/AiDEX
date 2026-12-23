import { composite, contrastRatio, mix, parseHex, toHex, withLightnessInGamut, type Rgba } from "../tokens/contrast";
import type { HexColor, ThemeBase } from "./format";

/** WCAG AA for text, and for graphics such as charts and focus rings. */
export const TEXT_CONTRAST = 4.5;
export const GRAPHIC_CONTRAST = 3;

export const BLACK: Rgba = [0, 0, 0, 1];
export const WHITE: Rgba = [255, 255, 255, 1];

/** The color with the most contrast on a background of this base, where every search for a readable color ends. */
export const strongest = (base: ThemeBase): Rgba => (base === "dark" ? WHITE : BLACK);

/**
 * About the palest red on dark, and the deepest on light, that nobody takes for plain text. Every ground has to
 * carry it, or there would be no status, link or code color for that ground that still has a hue.
 */
export const HUE_LIMIT: Record<ThemeBase, Rgba> = { dark: parseHex("#ffcccc")!, light: parseHex("#6e0a14")! };

/** Colors are measured as they are written: a hex value has 8 bits per channel. */
export const rounded = (color: Rgba): Rgba => parseHex(toHex(color))!;
export const hex = (value: HexColor): Rgba => parseHex(value)!;

/** `color` at `share` over an opaque ground. */
export const tint = (color: Rgba, share: number, ground: Rgba): Rgba => composite([color[0], color[1], color[2], color[3] * share], ground);

/** The lowest contrast a color has against any of these grounds. */
export const lowestContrast = (color: Rgba, grounds: readonly Rgba[]): number =>
  Math.min(...grounds.map((ground) => contrastRatio(color, ground)));

type Test = (color: Rgba) => boolean;

/**
 * The first color that passes on the way from `color` to `target`. The lightness moves and the hue stays; the
 * chroma goes down only where a color that light or dark cannot have it.
 * `target` is the answer when nothing before it passes, so give one that is known to.
 */
export function moveLightness(color: Rgba, target: Rgba, passes: Test): Rgba {
  if (passes(color)) return color;
  const lighter = target[0] > 0;
  for (let step = 1; step < 50; step++) {
    const moved = rounded(withLightnessInGamut(color, (lightness) => lightness + ((lighter ? 1 : 0) - lightness) * (step / 50)));
    if (passes(moved)) return moved;
  }
  return target;
}

/** `from` mixed into `to`, as strongly as passes but at most by `share`. With nothing left it is `to`. */
export function strongestMix(from: Rgba, to: Rgba, share: number, passes: Test): Rgba {
  for (let step = 20; step > 0; step--) {
    const mixed = rounded(mix(from, to, (share * step) / 20));
    if (passes(mixed)) return mixed;
  }
  return to;
}
