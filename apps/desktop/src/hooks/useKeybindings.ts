import { useEffect, useMemo, useRef } from "react";
import { hasModalLayer } from "@aidex/ui/primitives";
import { useAppearance } from "../app/providers/appearance";
import { useNavigation } from "../app/providers/navigation";
import { usePreferences } from "../app/providers/preferences";
import { formatKeyChord } from "../lib/keyChord";
import { chordOf, commandFor, effectiveBindings, isPrintKey, type Binding } from "../lib/keybindings";
import { isApplePlatform } from "../lib/platform";
import { viewOf } from "../lib/places";
import type { CommandId } from "../lib/shortcuts";
import { useModifierKeyLabel } from "./useModifierKeyLabel";

/** Every key that does something: the defaults with the user's own rules on top. */
export function useBindings(): readonly Binding[] {
  const { settings } = usePreferences();
  const { appearance } = useAppearance();
  // Read on the client only; nothing is bound while the page is prerendered.
  const apple = typeof navigator !== "undefined" && isApplePlatform();
  return useMemo(
    () => effectiveBindings(appearance.keybindings ?? [], settings.shortcuts, apple),
    [appearance.keybindings, settings.shortcuts, apple],
  );
}

/** The key of a command as it is shown, e.g. "Ctrl+K", or undefined while it has none. */
export function useCommandLabel(): (command: CommandId) => string | undefined {
  const bindings = useBindings();
  const modifier = useModifierKeyLabel();
  return (command) => {
    const chord = chordOf(command, bindings, typeof navigator !== "undefined" && isApplePlatform());
    return chord && formatKeyChord(chord, modifier);
  };
}

/** A field that holds a secret, shown or not. What is typed there is not a shortcut. */
const isSecretField = (target: EventTarget | null) =>
  target instanceof HTMLInputElement && (target.type === "password" || target.dataset.secret !== undefined);

const isTextField = (target: EventTarget | null) =>
  target instanceof HTMLElement && (target.isContentEditable || target.matches("input, textarea"));

/**
 * Runs the handler of the command that a key press anywhere in the window stands for. While a modal
 * layer (a dialog, the command palette, the image viewer) is open the key is swallowed and nothing
 * runs, so nothing acts behind the modal or pulls focus out of it. Handlers may change between
 * renders without rebinding.
 */
export function useCommandKeys(handlers: Partial<Record<CommandId, () => void>>) {
  const bindings = useBindings();
  const inThread = viewOf(useNavigation().route) === "thread";
  const latest = useRef({ handlers, bindings, inThread });
  latest.current = { handlers, bindings, inThread };
  useEffect(() => {
    const apple = isApplePlatform();
    const handleKeyDown = (event: KeyboardEvent) => {
      // 229: the key belongs to an input method. AltGr types characters on many keyboards.
      if (event.repeat || event.defaultPrevented || event.isComposing || event.keyCode === 229) return;
      if (event.getModifierState?.("AltGraph")) return;
      const { handlers, bindings, inThread } = latest.current;
      const command = isSecretField(event.target)
        ? undefined
        : commandFor(event, bindings, { inThread, textFocus: isTextField(event.target) }, apple);
      // There is nothing to print here, so Mod+P never opens the print dialog.
      if (!command && isPrintKey(event, apple)) event.preventDefault();
      const handler = command && handlers[command];
      if (!handler) return;
      event.preventDefault();
      if (hasModalLayer()) return;
      handler();
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, []);
}
