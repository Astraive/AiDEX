/** The color pairs the app draws, for the tests that measure the built-in themes and every theme file. */
import { composite, contrastRatio, resolveColor, type Variables } from "./contrast";

export type Base = "dark" | "light";

const TEXT_MINIMUM = 4.5;
/** Chart fills and focus rings are not text, so the limit for graphics applies. */
const GRAPHIC_MINIMUM = 3;

/** Text sits directly on these. */
export const SURFACES = ["bg", "surface", "surface-raised", "surface-hover", "surface-strong"];
/** Hover fill of icon buttons and the key hints. Only body text goes on it. */
const LIFTED = "surface-stronger";
export const TEXT = [
  "text",
  "text-secondary",
  "text-muted",
  "accent-text",
  "link",
  "success",
  "warning",
  "danger",
  "diff-addition",
  "diff-deletion",
  "diff-modified",
];
const STATUS = ["success", "warning", "danger", "diff-addition", "diff-deletion"];
/** The strongest share of its own color a status text may have behind it. */
export const STATUS_TINT = 15;

const PREFIX = "--aidex-";
export const token = (name: string) => `var(${PREFIX}color-${name})`;
export const tint = (color: string, percent: number) => `color-mix(in srgb, ${color} ${percent}%, transparent)`;

/** `layers` go from the opaque surface up; a see-through text color is painted on the result. */
export type Measure = (text: string, ...layers: string[]) => void;
export type Pairs = (measure: Measure, base: Base) => void;

/** Measures the pairs with one set of token values and names the ones that are too close. */
export function tooClose(names: Variables, base: Base, pairs: Pairs, minimum = TEXT_MINIMUM): string[] {
  const failures = new Set<string>();
  pairs((text, ...layers) => {
    const ground = layers.map((layer) => resolveColor(layer, names)).reduce((below, layer) => composite(layer, below));
    const ratio = contrastRatio(composite(resolveColor(text, names), ground), ground);
    if (!(ratio >= minimum)) failures.add(`${text} on ${layers.join(" + ")} is ${ratio.toFixed(2)}`);
  }, base);
  return [...failures];
}

export const onSurfaces: Pairs = (measure) => {
  for (const surface of SURFACES) for (const text of TEXT) measure(token(text), token(surface));
  for (const text of ["text", "text-secondary"]) measure(token(text), token(LIFTED));
};

export const onAccentTint: Pairs = (measure) => {
  for (const text of TEXT) measure(token(text), token("accent-soft"));
};

export const onOwnTint: Pairs = (measure) => {
  for (const surface of SURFACES) for (const status of STATUS) measure(token(status), token(surface), tint(token(status), STATUS_TINT));
};

export const onAccentFill: Pairs = (measure) => {
  for (const fill of ["accent", "accent-hover"]) measure(token("on-accent"), token(fill));
};

export const onDiffRows: Pairs = (measure) => {
  for (const text of ["text", "text-secondary", "text-muted"]) measure(token(text), token("diff-bg"));
  for (const side of ["addition", "deletion"]) {
    const row = token(`diff-${side}-bg`);
    for (const text of ["text", "text-secondary", `diff-${side}`]) measure(token(text), row);
    measure(token("text"), row, token(`diff-${side}-emphasis`));
  }
};

/** Fields, code blocks and the hover of outline buttons, which utilities fill with a share of a token. */
export const onFields: Pairs = (measure, base) => {
  for (const surface of ["bg", "surface", "surface-raised"]) {
    for (const text of TEXT) {
      measure(token(text), token(surface), tint(token("surface-hover"), 50));
      for (const share of base === "dark" ? [20, 30, 50] : [20]) measure(token(text), token(surface), tint(token("border-strong"), share));
    }
  }
};

export const charts: Pairs = (measure) => {
  for (const series of [1, 2, 3, 4, 5, 6]) {
    for (const surface of SURFACES.slice(0, 4)) measure(`var(${PREFIX}chart-${series})`, token(surface));
  }
};

export const focusRing: Pairs = (measure) => {
  for (const surface of SURFACES) measure(token("focus"), token(surface));
};

/** Everything above, for a theme that is not one of the built-in ones. */
export function unreadablePairs(names: Variables, base: Base): string[] {
  const text = [onSurfaces, onAccentTint, onOwnTint, onAccentFill, onDiffRows, onFields];
  return [
    ...text.flatMap((pairs) => tooClose(names, base, pairs)),
    ...[charts, focusRing].flatMap((pairs) => tooClose(names, base, pairs, GRAPHIC_MINIMUM)),
  ];
}
