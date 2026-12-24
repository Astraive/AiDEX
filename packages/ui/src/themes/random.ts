/** Random theme files for the property tests. Seeded, so a failure repeats. */

export type Random = () => number;

/** Mulberry32: numbers from 0 up to 1. */
export function seeded(seed: number): Random {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let value = Math.imul(state ^ (state >>> 15), 1 | state);
    value = (value + Math.imul(value ^ (value >>> 7), 61 | value)) ^ value;
    return ((value ^ (value >>> 14)) >>> 0) / 4294967296;
  };
}

export const oneOf = <Item>(random: Random, items: readonly Item[]): Item => items[Math.floor(random() * items.length)];

export function randomHex(random: Random): string {
  // Corners and grays are where contrast goes wrong first.
  if (random() < 0.2) return oneOf(random, ["#000000", "#ffffff", "#808080", "#777777", "#ff0000", "#00ff00", "#0000ff", "#ffff00"]);
  return `#${Math.floor(random() * 0x1000000).toString(16).padStart(6, "0")}`;
}
