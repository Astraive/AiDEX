// Requests hold text from repositories, models, and web pages. Characters that draw nothing or turn the
// reading direction around can make it read as something else, so what a person decides on shows them as
// codes. Nothing here changes what is sent or run.

/** Controls, line separators, and everything Unicode says to draw as nothing, plus three blank symbols. */
const UNSEEN = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}\u2800\ufffc\u{1d159}]/gu;

const EMOJI_BEFORE = /[\p{Extended_Pictographic}\p{Emoji_Modifier}\ufe0f]$/u;
const EMOJI_AFTER = /^\p{Extended_Pictographic}/u;
/** Scripts in which a joiner between two letters changes how they are written. */
const JOINED =
  "\\p{scx=Arab}\\p{scx=Syrc}\\p{scx=Mong}\\p{scx=Deva}\\p{scx=Beng}\\p{scx=Guru}\\p{scx=Gujr}\\p{scx=Orya}" +
  "\\p{scx=Taml}\\p{scx=Telu}\\p{scx=Knda}\\p{scx=Mlym}\\p{scx=Sinh}\\p{scx=Khmr}";
const JOINED_BEFORE = new RegExp(`(?=[${JOINED}])[\\p{L}\\p{M}]$`, "u");
const JOINED_AFTER = new RegExp(`^(?=[${JOINED}])[\\p{L}\\p{M}]`, "u");

const code = (character: string): string =>
  `[U+${character.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0")}]`;

/** Whether an unseen character does its usual work here: a line break, or part of an emoji or a word. */
function belongs(character: string, before: string, after: string): boolean {
  switch (character) {
    case "\n":
    case "\t":
      return true;
    case "\r":
      return after.startsWith("\n");
    case "\ufe0e":
    case "\ufe0f":
      return /\p{Extended_Pictographic}$/u.test(before) || (/[0-9#*]$/.test(before) && after.startsWith("\u20e3"));
    case "\u200d":
      if (EMOJI_BEFORE.test(before) && EMOJI_AFTER.test(after)) return true;
    // falls through
    case "\u200c":
      return JOINED_BEFORE.test(before) && JOINED_AFTER.test(after);
    default:
      return /[\u180b-\u180d\u180f]/.test(character) && /\p{Script=Mongolian}$/u.test(before);
  }
}

/** `text` with every character that cannot be seen written as a code, such as `[U+202E]`. */
export function visibleText(text: string): string {
  return text.replace(UNSEEN, (character, offset: number) => {
    const end = offset + character.length;
    return belongs(character, text.slice(Math.max(0, offset - 2), offset), text.slice(end, end + 2))
      ? character
      : code(character);
  });
}

/**
 * For commands, paths, and names, where only the ordinary space separates words: other spaces become codes
 * too. `./build`, an em space, and `--check` are one file name, not a program and its argument.
 */
export const visibleName = (text: string): string => visibleText(text).replace(/(?! )\p{Zs}/gu, code);

/** `text` with more than three empty lines in a row counted, so what follows them stays near the rest. */
export const countedLines = (text: string): string =>
  text.replace(/\n(?:[^\S\n]*\n){4,}/g, (run) => `\n[${run.split("\n").length - 2} empty lines]\n`);

/** A server name with every character outside ASCII as a code, since many look like a Latin letter. */
export const visibleHost = (host: string): string => visibleText(host).replace(/[^\x20-\x7e]/gu, code);

/** A unified diff like `visibleText`, except for the byte order mark a file may start with. */
export function visiblePatch(patch: string): string {
  const mark = patch.match(/^@@ -[01](?:,\d+)? \+[01](?:,\d+)? @@[^\n]*\n(?: \ufeff|(?:-[^\n]*\n)*?[-+]\ufeff)/m);
  if (!mark) return visibleText(patch);
  const start = mark.index! + mark[0].length;
  const shown = visibleText(patch.slice(0, start - 1)) + "\ufeff";
  // Changing the first line of such a file repeats the mark on the new line.
  const rest = patch.slice(start);
  const again = mark[0].at(-2) === "-" ? rest.match(/^[^\n]*\n(?:-[^\n]*\n)*\+\ufeff/) : null;
  if (!again) return shown + visibleText(rest);
  return `${shown}${visibleText(again[0].slice(0, -1))}\ufeff${visibleText(rest.slice(again[0].length))}`;
}
