// What the palette lists for what was typed, as pure functions.

export type Entry = {
  id: string;
  title: string;
  /** Other text it is found by, besides the title. */
  words?: string;
};

export type Group<E extends Entry> = { id: string; label: string; entries: readonly E[] };

/** `>` first narrows the palette to actions. */
export function parseQuery(query: string): { actionsOnly: boolean; needle: string } {
  const typed = query.trimStart();
  const actionsOnly = typed.startsWith(">");
  return { actionsOnly, needle: (actionsOnly ? typed.slice(1) : typed).trim().toLowerCase() };
}

/** How well an entry answers: its title starts with it, a word of the title does, or it only holds it. */
function score({ title, words }: Entry, needle: string): number {
  const name = title.toLowerCase();
  if (name.startsWith(needle)) return 4;
  if (name.split(/[\s/_-]+/).some((word) => word.startsWith(needle))) return 3;
  if (name.includes(needle)) return 2;
  return words?.toLowerCase().includes(needle) ? 1 : 0;
}

/**
 * The groups with at most `limit` entries each, best first. The group with the best entry comes first,
 * so that Enter opens the best answer; equal ones keep the order given. With nothing typed, every
 * entry counts.
 */
export function matchGroups<E extends Entry>(
  groups: readonly Group<E>[],
  needle: string,
  limit: number,
): Group<E>[] {
  return groups
    .map((group) => {
      const scored = group.entries
        .map((entry) => ({ entry, points: needle ? score(entry, needle) : 1 }))
        .filter(({ points }) => points > 0)
        .sort((a, b) => b.points - a.points)
        .slice(0, limit);
      return { group: { ...group, entries: scored.map(({ entry }) => entry) }, best: scored[0]?.points ?? 0 };
    })
    .filter(({ best }) => best > 0)
    .sort((a, b) => b.best - a.best)
    .map(({ group }) => group);
}
