// Letters in a command, path or address that can make it read as something else. They are not hidden,
// so they stay as they are, and a warning names them.
import { visibleText } from "@aidex/ui/visible-text";

const LATIN = /\p{Script=Latin}/u;
/** Alphabets with letters that look like Latin ones. */
const LOOKALIKE = /[\p{Script=Cyrillic}\p{Script=Greek}\p{Script=Armenian}\p{Script=Cherokee}\p{Script=Lisu}\p{Script=Coptic}]/gu;
/** Alphabets written from right to left, which also turn the order of the words around them. */
const RIGHT_TO_LEFT = /[\p{Script=Hebrew}\p{Script=Arabic}\p{Script=Syriac}\p{Script=Thaana}\p{Script=Nko}\p{Script=Adlam}]/u;
/** More than this many are not listed one by one. */
const LISTED = 5;

const codeOf = (letter: string): string => `U+${letter.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0")}`;

/** What to say about the letters of `text`, one sentence for each thing. */
export function letterWarnings(text: string): string[] {
  const found = new Set<string>();
  // Only a word that mixes them is suspicious: a file may well have a Greek name.
  for (const [word] of text.matchAll(/[\p{L}\p{M}\p{N}]+/gu))
    if (LATIN.test(word)) for (const [letter] of word.matchAll(LOOKALIKE)) found.add(letter);
  const letters = [...found].slice(0, LISTED).map((letter) => `“${visibleText(letter)}” (${codeOf(letter)})`);
  if (found.size > LISTED) letters.push(`${found.size - LISTED} more`);
  return [
    ...(found.size ? [`Some letters look like Latin ones, but are not: ${letters.join(", ")}.`] : []),
    ...(RIGHT_TO_LEFT.test(text)
      ? ["This has letters that are read from right to left, so its parts can be shown in another order than they are used."]
      : []),
  ];
}
