// Requests hold text from repositories, models, and web pages. Characters that take no space or reverse
// the reading direction can make it read as something else, so what a person decides on shows them as
// codes. Nothing here changes what is sent or run.

/** Controls, invisible formatting, line separators, and letters that draw nothing. */
const UNSEEN = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\u115f\u1160\u2800\u3164\uffa0]/gu;
/** Characters that change the order in which the text after them is drawn. */
const REORDERS = /[\u202a-\u202e\u2066-\u2069]/;
/** Enough blanks to push the rest of a line out of view; indentation stays. */
const LONG_GAP = /(?<=\S)[^\S\r\n]{20,}/gu;

const code = (character: string): string => `\\u{${character.codePointAt(0)?.toString(16)}}`;

/** Whether part of `text` is drawn in another order than it is stored in. */
export const reorders = (text: string): boolean => REORDERS.test(text);

/** `text` with every character that cannot be seen written as a code, such as `\u{202e}`. */
export function visibleText(text: string): string {
  return text.replace(UNSEEN, (character, offset: number) => {
    if (character === "\n" || character === "\t" || (character === "\r" && text[offset + 1] === "\n")) return character;
    // Joiners are part of the spelling in several scripts and in emoji.
    if ((character === "\u200c" || character === "\u200d") && text.charCodeAt(offset - 1) > 0x7f) return character;
    return code(character);
  });
}

/** `text` with each long gap inside a line replaced by its length. */
export const countedGaps = (text: string): string => text.replace(LONG_GAP, (gap) => ` [${gap.length} spaces] `);

/** A server name with every character outside ASCII as a code, since many look like a Latin letter. */
export const visibleHost = (host: string): string => visibleText(host).replace(/[^\x20-\x7e]/gu, code);
