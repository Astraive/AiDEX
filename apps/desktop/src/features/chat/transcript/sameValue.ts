/** Whether two values made of texts, numbers, lists and plain objects say the same. */
export function sameValue(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  const before = Object.entries(a);
  const after = b as Record<string, unknown>;
  return (
    before.length === Object.keys(after).length &&
    before.every(([key, value]) => Object.hasOwn(after, key) && sameValue(value, after[key]))
  );
}
