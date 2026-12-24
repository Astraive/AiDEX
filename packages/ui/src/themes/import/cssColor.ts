import { fromOklab, parseHex, type Rgba } from "../../tokens/contrast";

const NUMBER = /^([+-]?(?:\d+\.?\d*|\.\d+))(%|deg|turn|rad|)$/;

/** Reads one number: `share` is what 100% stands for. */
function amount(text: string, share: number): number {
  const match = NUMBER.exec(text);
  if (!match || (match[2] && match[2] !== "%")) return Number.NaN;
  return match[2] ? (Number(match[1]) / 100) * share : Number(match[1]);
}

/** Reads an angle, in degrees unless it says otherwise. */
function radians(text: string): number {
  const match = NUMBER.exec(text);
  const unit = { "": Math.PI / 180, deg: Math.PI / 180, turn: 2 * Math.PI, rad: 1 }[match?.[2] ?? "%"];
  return match && unit ? Number(match[1]) * unit : Number.NaN;
}

const clamp = (value: number, limit: number) => Math.min(limit, Math.max(0, value));

function fromHsl(hue: number, saturation: number, lightness: number, alpha: number): Rgba {
  const turns = (hue / Math.PI) * 6;
  const reach = saturation * Math.min(lightness, 1 - lightness);
  const channel = (offset: number) => {
    const at = (((offset + turns) % 12) + 12) % 12;
    return 255 * (lightness - reach * Math.max(-1, Math.min(at - 3, 9 - at, 1)));
  };
  return [channel(0), channel(8), channel(4), alpha];
}

/**
 * Reads a hex color, `black`, `white`, or `rgb()`, `hsl()` or `oklch()` with plain numbers, with commas or
 * without. Null for anything else: the result is numbers, so nothing of the text gets any further.
 */
export function readCssColor(text: string): Rgba | null {
  const value = text.trim().toLowerCase();
  if (value === "black") return [0, 0, 0, 1];
  if (value === "white") return [255, 255, 255, 1];
  const hex = parseHex(value);
  if (hex) return hex;
  const call = value.length > 64 ? null : /^(rgb|hsl|oklch)a?\(([^()]*)\)$/.exec(value);
  const parts = call?.[2].trim().split(/\s*[,/]\s*|\s+/) ?? [];
  if (!call || parts.length < 3 || parts.length > 4) return null;
  const [first, second, third] = parts;
  const alpha = clamp(parts[3] === undefined ? 1 : amount(parts[3], 1), 1);
  let color: Rgba;
  if (call[1] === "rgb") {
    const channel = (part: string) => clamp(amount(part, 255), 255);
    color = [channel(first), channel(second), channel(third), alpha];
  } else if (call[1] === "hsl") {
    // `hsl(210 40% 98%)`, and without the percent signs in the newer notation.
    const share = (part: string) => clamp(amount(part, 100) / 100, 1);
    color = fromHsl(radians(first), share(second), share(third), alpha);
  } else {
    const chroma = Math.max(0, amount(second, 0.4));
    const hue = radians(third);
    color = fromOklab(clamp(amount(first, 1), 1), chroma * Math.cos(hue), chroma * Math.sin(hue), alpha);
  }
  return color.every(Number.isFinite) ? color : null;
}
