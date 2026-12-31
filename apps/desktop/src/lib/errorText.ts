import { toAidexError } from "@aidex/client/errors";

/**
 * `text` as a sentence for people. AiDEX Core and what it uses write their messages in lowercase and without a
 * full stop. A first word that is a name with its own spelling, such as `fs_patch` or exFAT, stays as it is.
 */
export function asSentence(text: string): string {
  const trimmed = text.trim();
  if (!trimmed) return "";
  const capital = trimmed.replace(/^[a-z]+(?=[\s,:.!?]|$)/, (word) => word.charAt(0).toUpperCase() + word.slice(1));
  return /[.!?…]$/.test(capital) ? capital : `${capital}.`;
}

/** Why something did not work, as a sentence of its own. */
export const errorText = (error: unknown): string => asSentence(toAidexError(error).message);
