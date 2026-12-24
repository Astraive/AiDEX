import { toHex, type Rgba } from "../tokens/contrast";
import type { HexColor } from "./format";
import { TEXT_CONTRAST, hex } from "./readable";

/** A color of the file that was replaced because it is hard to read. */
export type ThemeAdjustment = {
  /** The field in the file, e.g. `colors.foregroundMuted`. */
  path: string;
  given: HexColor;
  used: HexColor;
  /** The lowest contrast `given` had where it is used, cut to two decimals, and what it needed. */
  contrast: number;
  minimum: number;
};

export type Choice = {
  measure: (color: Rgba) => number;
  minimum?: number;
  /** The built-in color, for a given one that fails. */
  builtIn: () => Rgba;
  /** A color that passes, for a missing one, or when the built-in one fails here too. */
  derive: () => Rgba;
};

export type Choose = (path: string, given: HexColor | undefined, choice: Choice) => Rgba;

/** Keeps a given color that reads, replaces one that does not and notes it, and derives a missing one. */
export function chooser(adjustments: ThemeAdjustment[]): Choose {
  return (path, given, { measure, minimum = TEXT_CONTRAST, builtIn, derive }) => {
    if (given === undefined) return derive();
    const color = hex(given);
    const contrast = measure(color);
    if (contrast >= minimum) return color;
    const fallback = builtIn();
    const used = measure(fallback) >= minimum ? fallback : derive();
    adjustments.push({ path, given, used: toHex(used), contrast: Math.floor(contrast * 100) / 100, minimum });
    return used;
  };
}
