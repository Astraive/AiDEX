// What the user chose to leave for later, for this window only. Nothing here says that a step is done:
// that is read from the drive. A restart of AiDEX offers the steps again.
import type { SkippableStepId } from "./steps";

const SKIPPED = "aidex.setup.skipped";
const DISMISSED = "aidex.setup.dismissed";

type Store = Pick<Storage, "getItem" | "setItem" | "removeItem">;

const SKIPPABLE: readonly SkippableStepId[] = ["agent", "model", "project"];

const read = (store: Store, key: string, drive: string): string[] => {
  try {
    const saved: unknown = JSON.parse(store.getItem(key) ?? "{}");
    const value = (saved as Record<string, unknown>)[drive];
    return Array.isArray(value) ? value.filter((item): item is string => typeof item === "string") : [];
  } catch {
    return [];
  }
};

const write = (store: Store, key: string, drive: string, value: readonly string[]): void => {
  let saved: Record<string, unknown> = {};
  try {
    saved = JSON.parse(store.getItem(key) ?? "{}") as Record<string, unknown>;
  } catch {
    // What cannot be read is replaced.
  }
  store.setItem(key, JSON.stringify({ ...saved, [drive]: value }));
};

export function skippedSteps(store: Store, drive: string): Set<SkippableStepId> {
  const saved = read(store, SKIPPED, drive);
  return new Set(SKIPPABLE.filter((id) => saved.includes(id)));
}

export function skipStep(store: Store, drive: string, id: SkippableStepId): void {
  write(store, SKIPPED, drive, [...skippedSteps(store, drive), id]);
}

export const isDismissed = (store: Store, drive: string): boolean => read(store, DISMISSED, drive).length > 0;

export const dismiss = (store: Store, drive: string): void => write(store, DISMISSED, drive, ["yes"]);

/** The guide is opened again, from its first missing step. */
export function reopen(store: Store, drive: string): void {
  write(store, DISMISSED, drive, []);
  write(store, SKIPPED, drive, []);
}
