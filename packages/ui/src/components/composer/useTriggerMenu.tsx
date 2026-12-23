"use client";

import { useId, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { CommandMenu, type CommandMenuItem, type CommandMenuSection } from "../overlay/CommandMenu/CommandMenu";
import { flattenCommandMenu } from "../overlay/CommandMenu/model";
import type { ComposerProps } from "./Composer";
import { findTrigger, replaceTrigger, type ComposerTrigger, type ComposerTriggerCharacter } from "./trigger";

export type TriggerMenuSource = {
  character: ComposerTriggerCharacter;
  /** Name of the list, e.g. "Commands". */
  label: string;
  /** Rows for what is typed after the character, best match first. */
  sections: (query: string) => readonly CommandMenuSection[];
  /** Runs a pick and returns the text that takes the place of what was typed, or "" to only remove it. */
  onPick: (item: CommandMenuItem) => string;
  loading?: boolean;
  loadingText?: string;
  emptyText?: string;
};

export type TriggerMenuOptions = {
  value: string;
  onValueChange: (value: string) => void;
  sources: readonly TriggerMenuSource[];
  /** The composer's `textareaRef`. */
  textareaRef: RefObject<HTMLTextAreaElement | null>;
  /** The composer's `ref`; the menu sits on it. */
  composerRef: RefObject<HTMLElement | null>;
  disabled?: boolean;
};

export type TriggerMenu = {
  /** What the caret is in while a menu shows, e.g. to ask for files that match `query`. */
  trigger: ComposerTrigger | null;
  /** Spread onto the `Composer`. */
  composerProps: Required<Pick<ComposerProps, "menu" | "suggestions" | "onSelectionChange" | "onKeyDown">>;
};

/**
 * The menus that `/`, `@` and `$` open in a `Composer`. Focus stays in the text: the arrow keys move through
 * the rows, Enter or Tab picks, Escape closes the menu until the caret leaves that word.
 */
export function useTriggerMenu({
  value,
  onValueChange,
  sources,
  textareaRef,
  composerRef,
  disabled = false,
}: TriggerMenuOptions): TriggerMenu {
  const listId = useId();
  const [activeId, setActiveId] = useState<string | null>(null);
  // The text the caret was reported for: after a change from outside, the old position means nothing.
  const [caret, setCaret] = useState<{ position: number; text: string } | null>(null);
  const [dismissed, setDismissed] = useState<number | null>(null);
  const pendingCaret = useRef<number | null>(null);

  const found =
    disabled || !caret || caret.text !== value
      ? null
      : findTrigger(value, caret.position, sources.map(({ character }) => character));
  const start = found?.start ?? null;
  useLayoutEffect(() => setDismissed((current) => (current === start ? current : null)), [start]);
  const trigger = found && dismissed !== found.start ? found : null;
  const source = sources.find(({ character }) => character === trigger?.character);
  const sections = trigger && source ? source.sections(trigger.query) : [];

  // A pick changes the text; the caret goes behind it once the field shows it.
  useLayoutEffect(() => {
    const position = pendingCaret.current;
    const field = textareaRef.current;
    if (position === null || !field) return;
    pendingCaret.current = null;
    field.focus();
    field.setSelectionRange(position, position);
    setCaret({ position, text: field.value });
  }, [value, textareaRef]);

  const pick = (item: CommandMenuItem) => {
    if (!trigger || !source) return;
    const next = replaceTrigger(value, trigger, source.onPick(item));
    if (next.text === value) {
      setDismissed(trigger.start);
      return;
    }
    pendingCaret.current = next.caret;
    onValueChange(next.text);
  };

  const open = trigger !== null;
  return {
    trigger,
    composerProps: {
      suggestions: { listId, open, activeId },
      onSelectionChange: () => {
        const field = textareaRef.current;
        // Nothing opens while text is selected.
        const single = field && field.selectionStart === field.selectionEnd;
        setCaret(single ? { position: field.selectionEnd, text: field.value } : null);
      },
      // The menu leaves Enter with Ctrl, Alt or Meta to the field. On a row that cannot run it must not
      // send the half-typed command either.
      onKeyDown: (event) => {
        if (event.key !== "Enter" || event.shiftKey || !open) return;
        if (flattenCommandMenu(sections).some((item) => item.id === activeId && item.disabled)) event.preventDefault();
      },
      menu: (
        <CommandMenu
          id={listId}
          open={open}
          anchorRef={composerRef}
          inputRef={textareaRef}
          query={trigger?.query}
          sections={sections}
          activeId={activeId}
          onActiveChange={setActiveId}
          onSelect={pick}
          onClose={() => trigger && setDismissed(trigger.start)}
          label={source?.label ?? "Suggestions"}
          loading={source?.loading}
          loadingText={source?.loadingText}
          emptyText={source?.emptyText ?? "Nothing matches"}
        />
      ),
    },
  };
}
