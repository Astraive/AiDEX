// What "Restore" does to the file, in words, before a person agrees to it.

const lines = (count: number) => (count === 1 ? "1 line" : `${count} lines`);

/**
 * `changes` counts the diff from the saved copy to the current file, when it could be read: its
 * added lines are what a restore removes, its removed lines are what comes back.
 */
export function restoreEffect(
  savedExists: boolean,
  currentExists: boolean,
  changes?: { additions: number; deletions: number },
): string {
  if (!savedExists)
    return "Restoring deletes this file. It did not exist before the agent's edit, so there is no earlier copy.";
  if (!currentExists) return "Restoring creates this file again from the saved copy.";
  if (!changes) return "Restoring replaces everything in the current file with the saved copy.";
  if (!changes.additions && !changes.deletions) return "The current file already matches the saved copy.";
  return `Restoring overwrites the current file with the saved copy: ${lines(changes.additions)} added since are removed and ${lines(changes.deletions)} removed since come back.`;
}
