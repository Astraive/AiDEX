// Keyboard chords written as "Mod+Shift+p": modifiers, then one key, joined by "+". `Mod` is ⌘ on
// Apple platforms and Ctrl elsewhere. Matching ignores letter case and requires the exact modifiers.

export type KeyChord = {
  mod: boolean;
  ctrl: boolean;
  meta: boolean;
  alt: boolean;
  shift: boolean;
  /** Lowercase `KeyboardEvent.key`, e.g. "p", ",", "arrowup". */
  key: string;
};

type Modifier = "mod" | "ctrl" | "meta" | "alt" | "shift";

const MODIFIERS: Record<string, Modifier> = {
  mod: "mod",
  cmd: "meta",
  command: "meta",
  meta: "meta",
  ctrl: "ctrl",
  control: "ctrl",
  alt: "alt",
  option: "alt",
  shift: "shift",
};

/** Parses a chord; null when it is empty, names an unknown modifier, or has no key. */
export function parseKeyChord(chord: string): KeyChord | null {
  const parts = chord
    .split("+")
    .map((part) => part.trim())
    .filter(Boolean);
  const key = parts.pop()?.toLowerCase();
  if (!key || key in MODIFIERS) return null;
  const parsed: KeyChord = { mod: false, ctrl: false, meta: false, alt: false, shift: false, key };
  for (const part of parts) {
    const modifier = MODIFIERS[part.toLowerCase()];
    if (!modifier) return null;
    parsed[modifier] = true;
  }
  return parsed;
}

export type KeyEventLike = Pick<KeyboardEvent, "key" | "code" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey">;

/**
 * Whether the press is this chord, by the key that was typed, or with `physical` by the key that was
 * pressed. A binding for the typed key goes first; see `commandFor`.
 */
export function matchesKeyChord(event: KeyEventLike, chord: KeyChord, apple: boolean, physical = false): boolean {
  const meta = chord.meta || (chord.mod && apple);
  const ctrl = chord.ctrl || (chord.mod && !apple);
  if (
    event.metaKey !== meta ||
    event.ctrlKey !== ctrl ||
    event.altKey !== chord.alt ||
    event.shiftKey !== chord.shift
  )
    return false;
  // Synthetic events (e.g. autofill) can arrive without a key.
  if (physical) return physicalKey(event, true) === chord.key;
  return Boolean(event.key) && keyName(event.key) === chord.key;
}

/** `KeyboardEvent.key` as a chord writes it; a space cannot stand in a chord. */
const keyName = (key: string) => (key === " " ? "space" : key.toLowerCase());

/**
 * The letter or digit of the physical key, where what was typed does not say which key is meant:
 * Shift on a digit, Option on macOS, a dead key, or a layout without Latin letters. A letter the
 * layout typed is taken as it is (on AZERTY, QWERTZ or Dvorak it sits elsewhere than on a US
 * keyboard), as is a zoom character on a digit key. Punctuation on a letter key is taken as it is
 * too when recording (AZERTY types "," where US keyboards have M), but not with `fallback`, for a
 * press that no binding took by what was typed (Thai types "?" on Ctrl+Shift+M).
 */
function physicalKey({ key, code }: KeyEventLike, fallback = false): string | null {
  const [, letter, digit] = /^(?:Key([A-Z])|Digit([0-9]))$/.exec(code) ?? [];
  const typed = key ? keyName(key) : "";
  if (letter) return (fallback ? /^[a-z0-9]$/ : /^[!-~]$/).test(typed) ? null : letter.toLowerCase();
  if (digit) return /^[a-z0-9=_-]$/.test(typed) ? null : digit;
  return null;
}

const HELD_ONLY = new Set(["control", "shift", "alt", "meta", "altgraph", "capslock", "os"]);

/**
 * The chord a key press writes, with the platform's command modifier as `Mod`, so that saved rules
 * work on every computer the drive visits. Null while only modifiers are held.
 */
export function chordFromEvent(event: KeyEventLike, apple: boolean): string | null {
  if (!event.key || HELD_ONLY.has(event.key.toLowerCase())) return null;
  const key = physicalKey(event) ?? keyName(event.key);
  return [
    ...((apple ? event.metaKey : event.ctrlKey) ? ["Mod"] : []),
    ...(apple && event.ctrlKey ? ["Ctrl"] : []),
    ...(!apple && event.metaKey ? ["Meta"] : []),
    ...(event.altKey ? ["Alt"] : []),
    ...(event.shiftKey ? ["Shift"] : []),
    key,
  ].join("+");
}

/** Equal for two chords that the same key press matches on this platform. */
export function chordSignature(chord: KeyChord, apple: boolean): string {
  const meta = chord.meta || (chord.mod && apple);
  const ctrl = chord.ctrl || (chord.mod && !apple);
  return [meta, ctrl, chord.alt, chord.shift].map(Number).join("") + chord.key;
}

const ARROWS: Record<string, string> = { arrowup: "↑", arrowdown: "↓", arrowleft: "←", arrowright: "→" };

/** Key caps for a chord, e.g. ["Ctrl", "Shift", "M"], with `Mod` shown as `modifierLabel`. */
export function keyChordParts(chord: string, modifierLabel: string): string[] {
  const parsed = parseKeyChord(chord);
  if (!parsed) return [chord];
  return [
    ...(parsed.mod ? [modifierLabel] : []),
    ...(parsed.ctrl ? ["Ctrl"] : []),
    ...(parsed.meta ? ["⌘"] : []),
    ...(parsed.alt ? ["Alt"] : []),
    ...(parsed.shift ? ["Shift"] : []),
    ARROWS[parsed.key] ??
      (parsed.key.length === 1 ? parsed.key.toUpperCase() : parsed.key[0].toUpperCase() + parsed.key.slice(1)),
  ];
}

/** A chord as one label, e.g. "Ctrl+Shift+M" or "⌘+Shift+M". */
export function formatKeyChord(chord: string, modifierLabel: string): string {
  return keyChordParts(chord, modifierLabel).join("+");
}
