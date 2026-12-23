// Finds what a menu in the composer should list from the text before the caret. No DOM or React.

/** `/` for commands, `@` for files and other things to point at, `$` for skills. */
export type ComposerTriggerCharacter = "/" | "@" | "$";

export type ComposerTrigger = {
  character: ComposerTriggerCharacter;
  /** What is typed after the character. */
  query: string;
  /** Where the character and its query are in the text; a pick takes their place. */
  start: number;
  end: number;
};

/**
 * The trigger that ends at the caret, or null. `/` only counts at the start of a line, so paths and "and/or"
 * stay text. `@` and `$` count at the start of a word, so mail addresses and prices in words stay text too.
 */
export function findTrigger(text: string, caret: number, characters: readonly ComposerTriggerCharacter[]): ComposerTrigger | null {
  const end = Math.max(0, Math.min(text.length, caret));
  const word = /\S*$/.exec(text.slice(0, end))![0];
  const start = end - word.length;
  const character = characters.find((candidate) => word.startsWith(candidate));
  if (!character) return null;
  if (character === "/" && start > 0 && text[start - 1] !== "\n") return null;
  return { character, query: word.slice(1), start, end };
}

/** `text` with the trigger replaced, and where the caret goes. A pick that ends in a space keeps only one. */
export function replaceTrigger(text: string, { start, end }: ComposerTrigger, replacement: string): { text: string; caret: number } {
  const rest = text.slice(end);
  const after = replacement.endsWith(" ") && rest.startsWith(" ") ? rest.slice(1) : rest;
  return { text: `${text.slice(0, start)}${replacement}${after}`, caret: start + replacement.length };
}
