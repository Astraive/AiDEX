// Which command a key press runs. The defaults come first and the user's rules after them, and the
// last rule that matches wins. A command with a rule of its own loses its default key.
import type { AppPreferences, KeybindingRule, KeybindingWhen } from "@aidex/client/dto/preferences";
import { zoomKeyAction } from "../app/providers/appearanceState";
import { chordSignature, matchesKeyChord, parseKeyChord, type KeyEventLike } from "./keyChord";
import { keyCommands, type CommandId, type KeyCommand } from "./shortcuts";

export const MAX_RULES = 256;

export const whenChoices: readonly { value: KeybindingWhen | ""; label: string }[] = [
  { value: "", label: "Anywhere" },
  { value: "in_thread", label: "In a thread" },
  { value: "not_in_thread", label: "Outside a thread" },
  { value: "text_focus", label: "While typing" },
  { value: "not_text_focus", label: "While not typing" },
];

export const whenLabel = (when: KeybindingWhen | undefined): string =>
  whenChoices.find(({ value }) => value === (when ?? ""))?.label ?? "Anywhere";

export type Binding = { command: CommandId; chord: string; when?: KeybindingWhen; custom: boolean };

/** What the conditions look at. */
export type KeyContext = { inThread: boolean; textFocus: boolean };

export const holds = (when: KeybindingWhen | undefined, { inThread, textFocus }: KeyContext): boolean => {
  switch (when) {
    case undefined:
      return true;
    case "in_thread":
      return inThread;
    case "not_in_thread":
      return !inThread;
    case "text_focus":
      return textFocus;
    case "not_text_focus":
      return !textFocus;
    // A condition of a newer version: the rule never applies.
    default:
      return false;
  }
};

const opposite: Partial<Record<KeybindingWhen, KeybindingWhen>> = {
  in_thread: "not_in_thread",
  not_in_thread: "in_thread",
  text_focus: "not_text_focus",
  not_text_focus: "text_focus",
};

/** Whether two conditions can hold at the same time. */
const overlap = (a: KeybindingWhen | undefined, b: KeybindingWhen | undefined) => !a || opposite[a] !== b;

/** Moving by word, line or page, and selecting that way. */
const CARET_KEYS = ["arrowleft", "arrowright", "arrowup", "arrowdown", "home", "end"];
const caretChords = (modifier: string) => CARET_KEYS.flatMap((key) => [`${modifier}+${key}`, `${modifier}+Shift+${key}`]);

/**
 * Keys that edit text or move around a dialog; Mod+Shift+V pastes as text. The zoom keys are those of
 * `zoomKeyAction`.
 */
const RESERVED = [
  ..."cvxaz".split("").map((key) => `Mod+${key}`),
  "Mod+Shift+v",
  "Mod+insert",
  "Mod+Shift+z",
  "Mod+y",
  ...caretChords("Mod"),
];
/** Option moves by word on Apple platforms, and with ⌘ and Shift it pastes as text. */
const RESERVED_APPLE = [...caretChords("Alt"), "Mod+Alt+Shift+v"];
const NEVER = new Set(["enter", "escape", "tab", "backspace", "delete", "dead", "unidentified", "+"]);

/** Why `chord` cannot be a shortcut, or null when it can. */
export function chordProblem(chord: string, apple: boolean): string | null {
  const parsed = parseKeyChord(chord);
  if (!parsed) return "That is not a key that can be used.";
  if (NEVER.has(parsed.key)) return "That key is already used to type or move around.";
  const functionKey = /^f([1-9]|1[0-2])$/.test(parsed.key);
  if (!functionKey && !(parsed.mod || parsed.ctrl || parsed.meta || parsed.alt))
    return `Add ${apple ? "⌘, Ctrl" : "Ctrl"} or Alt, so that typing does not run it.`;
  const onlyAlt = parsed.alt && !parsed.mod && !parsed.ctrl && !parsed.meta;
  if (apple && onlyAlt && (parsed.key.length === 1 || parsed.key === "space"))
    return "Option with this key types a character. Add ⌘ or Ctrl.";
  const reserved = apple ? [...RESERVED, ...RESERVED_APPLE] : RESERVED;
  const zooms = zoomKeyAction(
    {
      key: parsed.key,
      code: "",
      metaKey: parsed.meta || (parsed.mod && apple),
      ctrlKey: parsed.ctrl || (parsed.mod && !apple),
      altKey: parsed.alt,
      shiftKey: parsed.shift,
      isComposing: false,
    },
    apple,
  );
  const signature = chordSignature(parsed, apple);
  if (zooms || reserved.some((chord) => chordSignature(parseKeyChord(chord)!, apple) === signature))
    return "That key is already used for editing or zoom.";
  return null;
}

const usable = (chord: string | undefined, apple: boolean): chord is string =>
  Boolean(chord) && chordProblem(chord!, apple) === null;

/** The key a command has while the user set no rule for it. */
function defaultBinding(
  { id, defaultKey, preference, when }: KeyCommand,
  shortcuts: AppPreferences["shortcuts"] | undefined,
  apple: boolean,
): Binding[] {
  const saved = preference && shortcuts?.[preference.action];
  const own = preference && saved !== preference.shipped && usable(saved, apple) ? saved : undefined;
  const chord = own ?? defaultKey;
  return chord ? [{ command: id, chord, when, custom: Boolean(own) }] : [];
}

/** Every key that does something, in the order they are read. */
export function effectiveBindings(
  rules: readonly KeybindingRule[],
  shortcuts: AppPreferences["shortcuts"] | undefined,
  apple: boolean,
): Binding[] {
  const known = new Set<string>(keyCommands.map(({ id }) => id));
  const ruled = new Set(rules.map(({ command }) => command));
  return [
    ...keyCommands.filter(({ id }) => !ruled.has(id)).flatMap((command) => defaultBinding(command, shortcuts, apple)),
    ...rules.flatMap(({ key, command, when }) =>
      known.has(command) && usable(key, apple) ? [{ command: command as CommandId, chord: key, when, custom: true }] : [],
    ),
  ];
}

/**
 * The command a key press runs: the last binding that matches what was typed, where it applies. Only
 * when there is none does the physical key count, for layouts that type no Latin letter there.
 */
export function commandFor(
  event: KeyEventLike,
  bindings: readonly Binding[],
  context: KeyContext,
  apple: boolean,
): CommandId | undefined {
  const find = (physical: boolean) =>
    bindings.findLast(
      ({ chord, when }) => holds(when, context) && matchesKeyChord(event, parseKeyChord(chord)!, apple, physical),
    );
  return (find(false) ?? find(true))?.command;
}

/** Mod+P, which a webview would answer with its print dialog. */
export function isPrintKey(event: KeyEventLike, apple: boolean): boolean {
  const chord = parseKeyChord("Mod+p")!;
  return matchesKeyChord(event, chord, apple) || matchesKeyChord(event, chord, apple, true);
}

const signatureOf = (chord: string, apple: boolean) => chordSignature(parseKeyChord(chord)!, apple);

/** The other bindings on the same key, where both can apply; `wins` says whether the other one does. */
export function conflictsOf(
  binding: Binding,
  bindings: readonly Binding[],
  apple: boolean,
): { other: Binding; wins: boolean }[] {
  const at = bindings.indexOf(binding);
  const signature = signatureOf(binding.chord, apple);
  return bindings.flatMap((other, index) =>
    other.command !== binding.command &&
    signatureOf(other.chord, apple) === signature &&
    overlap(binding.when, other.when)
      ? [{ other, wins: index > at }]
      : [],
  );
}

/** The key to show for a command: its last one that no later binding takes over everywhere. */
export function chordOf(command: CommandId, bindings: readonly Binding[], apple: boolean): string | undefined {
  return bindings.findLast(
    (binding) =>
      binding.command === command &&
      !conflictsOf(binding, bindings, apple).some(
        ({ other, wins }) => wins && (!other.when || other.when === binding.when),
      ),
  )?.chord;
}

export const commandLabel = (id: CommandId): string => keyCommands.find((command) => command.id === id)!.label;

/** The rules with this key alone for the command; an empty key leaves it without one. */
export const withRule = (
  rules: readonly KeybindingRule[],
  command: CommandId,
  key: string,
  when?: KeybindingWhen,
): KeybindingRule[] => [...withoutRules(rules, command), { key, command, ...(when ? { when } : {}) }];

/** The rules without any for the command, which gives it its default key back. */
export const withoutRules = (rules: readonly KeybindingRule[], command: CommandId): KeybindingRule[] =>
  rules.filter((rule) => rule.command !== command);
