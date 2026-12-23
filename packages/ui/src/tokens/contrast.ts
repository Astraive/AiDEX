/** Color math for the tokens: resolves the expressions the token files use, and measures contrast. Needs no browser. */

/** Red, green and blue 0-255, alpha 0-1. */
export type Rgba = readonly [red: number, green: number, blue: number, alpha: number];

/** Custom properties by name, e.g. `--aidex-color-bg`. */
export type Variables = ReadonlyMap<string, string>;

const NAMED: Record<string, Rgba> = {
  black: [0, 0, 0, 1],
  white: [255, 255, 255, 1],
  transparent: [0, 0, 0, 0],
};

function splitArguments(text: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let start = 0;
  for (let index = 0; index < text.length; index++) {
    if (text[index] === "(") depth++;
    else if (text[index] === ")") depth--;
    else if (text[index] === "," && depth === 0) {
      parts.push(text.slice(start, index).trim());
      start = index + 1;
    }
  }
  parts.push(text.slice(start).trim());
  return parts;
}

/** A `color-mix()` argument: a color with an optional trailing percentage. */
function mixArgument(text: string): { color: string; share: number | null } {
  const match = /^(.*?)\s+([\d.]+)%$/.exec(text);
  return match ? { color: match[1], share: Number(match[2]) / 100 } : { color: text, share: null };
}

const toLinear = (value: number) => {
  const share = value / 255;
  return share <= 0.04045 ? share / 12.92 : ((share + 0.055) / 1.055) ** 2.4;
};

/** Back to 0-255. A color outside sRGB is clipped per channel, as browsers do when they paint it. */
const fromLinear = (value: number) => {
  const share = Math.min(1, Math.max(0, value));
  return 255 * (share <= 0.0031308 ? 12.92 * share : 1.055 * share ** (1 / 2.4) - 0.055);
};

/** `#rrggbb`, or `#rrggbbaa` when the color is see-through. */
export function toHex(color: Rgba): string {
  const channels = color[3] < 1 ? [color[0], color[1], color[2], color[3] * 255] : color.slice(0, 3);
  return `#${channels.map((channel) => Math.round(channel).toString(16).padStart(2, "0")).join("")}`;
}

/** Reads `#rgb`, `#rgba`, `#rrggbb` and `#rrggbbaa`; null for anything else. */
export function parseHex(text: string): Rgba | null {
  const hex = /^#([\da-f]{3,4}|[\da-f]{6}|[\da-f]{8})$/i.exec(text)?.[1];
  if (!hex) return null;
  const pairs = hex.length < 6 ? [...hex].map((digit) => digit + digit) : (hex.match(/../g) ?? []);
  const [red, green, blue, alpha = 255] = pairs.map((pair) => Number.parseInt(pair, 16));
  return [red, green, blue, alpha / 255];
}

/** `color-mix(in srgb, from share, to)`. Mixing with a see-through color keeps the color and lowers its alpha. */
export function mix(from: Rgba, to: Rgba, share: number): Rgba {
  const alpha = from[3] * share + to[3] * (1 - share);
  const channel = (index: 0 | 1 | 2) =>
    alpha === 0 ? 0 : (from[index] * from[3] * share + to[index] * to[3] * (1 - share)) / alpha;
  return [channel(0), channel(1), channel(2), alpha];
}

type Channels = readonly [number, number, number];

/** OKLab to linear sRGB (Ottosson's matrices). Channels outside 0-1 mean that sRGB has no such color. */
function oklabToLinear(lightness: number, a: number, b: number): Channels {
  const long = (lightness + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const medium = (lightness - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const short = (lightness - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    4.0767416621 * long - 3.3077115913 * medium + 0.2309699292 * short,
    -1.2684380046 * long + 2.6097574011 * medium - 0.3413193965 * short,
    -0.0041960863 * long - 0.7034186147 * medium + 1.707614701 * short,
  ];
}

/** OKLab to sRGB. */
export function fromOklab(lightness: number, a: number, b: number, alpha: number): Rgba {
  const [red, green, blue] = oklabToLinear(lightness, a, b);
  return [fromLinear(red), fromLinear(green), fromLinear(blue), alpha];
}

export function toOklab(color: Rgba): Channels {
  const [red, green, blue] = [toLinear(color[0]), toLinear(color[1]), toLinear(color[2])];
  const l = Math.cbrt(0.4122214708 * red + 0.5363325363 * green + 0.0514459929 * blue);
  const m = Math.cbrt(0.2119034982 * red + 0.6806995451 * green + 0.1073969566 * blue);
  const s = Math.cbrt(0.0883024619 * red + 0.2817188376 * green + 0.6299787005 * blue);
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ];
}

/** Changes the OKLCH lightness of a color and keeps its chroma and hue, as `oklch(from …)` does. */
export function withLightness(color: Rgba, change: (lightness: number) => number): Rgba {
  const [lightness, a, b] = toOklab(color);
  return fromOklab(change(lightness), a, b, color[3]);
}

/**
 * Like `withLightness`, but where sRGB has no color of that chroma it takes the strongest one there is. Clipping
 * the channels instead changes the hue, and turns a light red into white.
 */
export function withLightnessInGamut(color: Rgba, change: (lightness: number) => number): Rgba {
  const [from, a, b] = toOklab(color);
  const lightness = change(from);
  const fits = (share: number) => oklabToLinear(lightness, a * share, b * share).every((channel) => channel > -1e-4 && channel < 1 + 1e-4);
  let share = 1;
  if (!fits(share)) {
    share = 0;
    for (let step = 0.5; step > 0.001; step /= 2) if (fits(share + step)) share += step;
  }
  return fromOklab(lightness, a * share, b * share, color[3]);
}

/**
 * Computes a color built from hex values, `black`, `white`, `transparent`, `var(--name)`,
 * `color-mix(in srgb, …)` and `oklch(from … min(l, n) c h)` (or `max`). Anything else throws, so an
 * unsupported token cannot pass a check unnoticed.
 */
export function resolveColor(expression: string, variables: Variables): Rgba {
  const text = expression.trim();
  if (Object.hasOwn(NAMED, text)) return NAMED[text];
  const hex = parseHex(text);
  if (hex) return hex;
  const variable = /^var\((--[\w-]+)\)$/.exec(text);
  if (variable) {
    const value = variables.get(variable[1]);
    if (value === undefined) throw new Error(`${variable[1]} is not defined`);
    return resolveColor(value, variables);
  }
  const mixture = /^color-mix\((.*)\)$/.exec(text);
  if (mixture) {
    const [space, first, second, ...rest] = splitArguments(mixture[1]);
    if (space !== "in srgb" || !first || !second || rest.length > 0) throw new Error(`Unsupported color: ${text}`);
    const a = mixArgument(first);
    const b = mixArgument(second);
    if (a.share !== null && b.share !== null) throw new Error(`Give one percentage: ${text}`);
    const share = a.share ?? (b.share === null ? 0.5 : 1 - b.share);
    return mix(resolveColor(a.color, variables), resolveColor(b.color, variables), share);
  }
  const relative = /^oklch\(from (.+) (min|max)\(l, ([\d.]+)\) c h\)$/.exec(text);
  if (relative) {
    const limit = Number(relative[3]);
    return withLightness(resolveColor(relative[1], variables), (lightness) => Math[relative[2] as "min" | "max"](lightness, limit));
  }
  throw new Error(`Unsupported color: ${text}`);
}

/** Paints `top` over an opaque `bottom`. */
export function composite(top: Rgba, bottom: Rgba): Rgba {
  const channel = (index: 0 | 1 | 2) => top[index] * top[3] + bottom[index] * (1 - top[3]);
  return [channel(0), channel(1), channel(2), 1];
}

/** WCAG relative luminance, 0 (black) to 1 (white). */
export function luminance(color: Rgba): number {
  return 0.2126 * toLinear(color[0]) + 0.7152 * toLinear(color[1]) + 0.0722 * toLinear(color[2]);
}

/** WCAG 2 contrast ratio of two opaque colors, 1 to 21. */
export function contrastRatio(a: Rgba, b: Rgba): number {
  const first = luminance(a);
  const second = luminance(b);
  return (Math.max(first, second) + 0.05) / (Math.min(first, second) + 0.05);
}
