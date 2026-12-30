"use client";

import { cn } from "cn";
import { useLayoutEffect, useMemo, useRef, useState, type ReactNode, type Ref } from "react";
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from "#components/ui/command";
import { Dialog, DialogContent, DialogTitle } from "#components/ui/dialog";
import { LoaderIcon } from "../../../icons/interface";
import { isInputMethodKey } from "../../../primitives/inputMethod";
import { Kbd } from "../../../primitives/Kbd";
import { useModalProps } from "../modalFocus";
import {
  CommandMenuRow,
  type CommandMenuItem,
  type CommandMenuSection,
} from "./CommandMenu";
import { commandMenuOptionId, commandMenuStatus, flattenCommandMenu, resolveCommandMenuActive } from "./model";

export type CommandPaletteProps = {
  open: boolean;
  /** Escape, a press on the backdrop, or the caller after a pick. */
  onClose: () => void;
  /** Accessible name of the dialog, e.g. "Search". */
  label: string;
  /** Accessible name of the search field (default `label`). */
  inputLabel?: string;
  placeholder?: string;
  query: string;
  onQueryChange: (query: string) => void;
  /** Results, best match first; the caller filters them from `query`. */
  sections: readonly CommandMenuSection[];
  /** Enter or a click on a row that can run. The palette stays open until `onClose`. */
  onSelect: (item: CommandMenuItem) => void;
  /** The search field, which has focus while the palette is open. */
  inputRef?: Ref<HTMLInputElement>;
  /** Shows `loadingText` while there are no rows yet. */
  loading?: boolean;
  loadingText?: string;
  emptyText?: string;
  /** Content between the field and the results, e.g. a `Notice` about a failed lookup. */
  notice?: ReactNode;
  /** Replaces the key hints under the results. */
  footer?: ReactNode;
};

/**
 * A search dialog for jumping somewhere: a search field that keeps focus, and a list of results.
 * ArrowUp/ArrowDown move the highlight, Enter on its own runs it, Escape or a press outside closes and returns
 * focus to where it was. Fully controlled: the caller owns the query and filters `sections` from it.
 */
export function CommandPalette({
  open,
  onClose,
  label,
  inputLabel,
  placeholder,
  query,
  onQueryChange,
  sections,
  onSelect,
  inputRef,
  loading = false,
  loadingText = "Searching…",
  emptyText = "No results.",
  notice,
  footer,
}: CommandPaletteProps) {
  const items = useMemo(() => flattenCommandMenu(sections), [sections]);
  const [activeId, setActiveId] = useState<string | null>(null);

  // Opening, or a new query, highlights the first row even when it is disabled, so Enter never runs a
  // lower match in place of the best one; afterwards the highlight stays on its row while that row is
  // listed. A layout effect, so Enter never acts on a stale row.
  const previousRef = useRef({ open: false, query });
  useLayoutEffect(() => {
    const previous = previousRef.current;
    previousRef.current = { open, query };
    if (!open) return;
    const next = resolveCommandMenuActive(items, activeId, !previous.open || previous.query !== query);
    if (next !== activeId) setActiveId(next);
  }, [open, query, items, activeId]);

  // A leading ">" narrows a search to actions; it is not text to mark in their names.
  const highlight = query.replace(/^\s*>/, "").trim();
  const modalProps = useModalProps(open);

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <DialogContent
        {...modalProps}
        showCloseButton={false}
        className="top-[max(1rem,10vh)] flex max-h-[min(420px,calc(100dvh-max(1rem,10vh)-1rem))] translate-y-0 flex-col gap-0 overflow-hidden p-0 sm:max-w-[min(576px,calc(100%-2rem))]"
      >
        <DialogTitle className="sr-only">{label}</DialogTitle>
        <Command
          className="min-h-0 flex-auto"
          // The caller filtered the rows; the highlight follows the rule above.
          filter={false}
          autoHighlight={false}
          loop
          value={activeId}
          onValueChange={setActiveId}
          query={query}
          onQueryChange={(next, details) => {
            // Escape closes at the first press, as the hint says, rather than emptying the field first.
            if (details.reason === "escape-key") {
              details.cancel();
              onClose();
            } else onQueryChange(next);
          }}
          status={loading ? "loading" : "idle"}
          announcement={() => commandMenuStatus(items, { loading, loadingText, emptyText })}
        >
          <div className="relative shrink-0 **:data-[slot=input-group]:focus-within:border-ring **:data-[slot=input-group]:focus-within:ring-3 **:data-[slot=input-group]:focus-within:ring-ring/50">
            <CommandInput
              ref={inputRef}
              aria-label={inputLabel ?? label}
              placeholder={placeholder}
              autoComplete="off"
              autoCorrect="off"
              spellCheck={false}
              // With a modifier held, Enter is another shortcut, such as the composer's, not a pick.
              // Nor is the Enter that confirms an input method's word.
              onKeyDown={(event) => {
                const other = event.altKey || event.ctrlKey || event.metaKey || event.shiftKey;
                if (event.key === "Enter" && (other || isInputMethodKey(event.nativeEvent))) {
                  event.preventDefault();
                }
              }}
            />
            {loading ? (
              <LoaderIcon
                aria-hidden="true"
                className="pointer-events-none absolute top-[calc(50%+2px)] right-(--aidex-space-3) size-4 -translate-y-1/2 animate-spin text-muted-foreground"
              />
            ) : null}
          </div>
          {notice ? <div className="shrink-0 p-(--aidex-space-1) pb-0">{notice}</div> : null}
          <CommandList aria-label={label} className="max-h-none min-h-0 flex-auto">
            {sections.map((section) =>
              section.items.length === 0 ? null : (
                <CommandGroup key={section.id} heading={section.label}>
                  {section.items.map((item) => (
                    <CommandMenuRow
                      key={item.id}
                      item={item}
                      highlight={highlight}
                      render={(text) => (
                        <CommandItem
                          id={commandMenuOptionId("palette", item.id)}
                          value={item.id}
                          // Not the part's own `disabled`, which the arrow keys would skip.
                          aria-disabled={item.disabled || undefined}
                          onSelect={() => {
                            if (!item.disabled) onSelect(item);
                          }}
                          className={cn(
                            // The fill alone is close to the palette's own color; the outline marks the row Enter opens.
                            "cursor-pointer inset-ring-accent-text data-highlighted:inset-ring [&>svg:last-child]:hidden",
                            item.disabled && "cursor-not-allowed *:opacity-55",
                          )}
                        >
                          {text}
                        </CommandItem>
                      )}
                    />
                  ))}
                </CommandGroup>
              ),
            )}
          </CommandList>
          <CommandEmpty className="shrink-0">{loading ? loadingText : emptyText}</CommandEmpty>
          <div
            className={cn(
              "flex shrink-0 flex-wrap items-center gap-x-(--aidex-space-4) gap-y-(--aidex-space-1) px-(--aidex-space-2) py-(--aidex-space-1-5) text-xs text-muted-foreground",
              footer === undefined && "in-data-[keyboard-hints=false]:hidden",
            )}
          >
            {footer ?? (
              <>
                <span className="inline-flex items-center gap-(--aidex-space-1)">
                  <Kbd>↑</Kbd>
                  <Kbd>↓</Kbd> to move
                </span>
                <span className="inline-flex items-center gap-(--aidex-space-1)">
                  <Kbd>Enter</Kbd> to open
                </span>
                <span className="inline-flex items-center gap-(--aidex-space-1)">
                  <Kbd>Esc</Kbd> to close
                </span>
              </>
            )}
          </div>
        </Command>
      </DialogContent>
    </Dialog>
  );
}
