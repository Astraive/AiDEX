"use client";

import { cn } from "cn";
import { useContext, useEffect, useRef, useState, type CSSProperties, type KeyboardEvent as ReactKeyboardEvent, type ReactNode, type RefObject } from "react";
import { Popover as BasePopover, PopoverContent } from "#components/ui/popover";
import { inNotifications, LAYER_ATTRIBUTE } from "./openLayers";
import { PopupColors } from "./popupColors";
import { useReturnFocus } from "./returnFocus";
import { tabbableAfter, tabbablesIn } from "./tabbable";

export type PopoverPlacement = "bottom-start" | "bottom-end" | "top-start" | "top-end";

export type PopoverProps = {
  open: boolean;
  /** Called with `false` on Escape, an outside pointer press, or focus leaving the popover. */
  onOpenChange: (open: boolean) => void;
  /**
   * Element the popover is positioned against. Focus returns to it when the popover closes from inside,
   * once it is enabled, unless the page has moved focus elsewhere.
   */
  anchorRef: RefObject<HTMLElement | null>;
  /** Preferred side and alignment; the popover flips vertically when it would overflow the viewport. */
  placement?: PopoverPlacement;
  /** Gap between the anchor and the popover in pixels (default 4). */
  offset?: number;
  /** Accessible name; use `labelledBy` instead when a visible heading names the popover. */
  label?: string;
  labelledBy?: string;
  /** `group` suits a surface that only wraps another widget, e.g. a listbox driven from a text field. */
  role?: "dialog" | "menu" | "listbox" | "group";
  /** Element focused on open; defaults to the first focusable element inside the popover. */
  initialFocusRef?: RefObject<HTMLElement | null>;
  /**
   * When false, focus stays where it is on open and is not moved back on close: for a popup driven
   * from a text field that keeps focus (combobox pattern with `aria-activedescendant`). Default true.
   */
  autoFocus?: boolean;
  /** Sizes the popover to the anchor's width, e.g. a suggestion list under a composer. */
  matchAnchorWidth?: boolean;
  /**
   * Element to render the popover into. By default that is `document.body`, so its fields never belong to
   * a form around the anchor, which Enter in one of them would submit; Tab still reaches it right after
   * its anchor. One that focus never enters (`autoFocus={false}`) stays where it is used.
   */
  container?: HTMLElement | null;
  /** Id of the popover surface, e.g. for the trigger's `aria-controls`. */
  id?: string;
  className?: string;
  children: ReactNode;
};

/** The room beside the anchor, for a list inside that scrolls. */
const SIZES = {
  "--aidex-popover-available-height": "var(--available-height)",
  "--aidex-popover-available-width": "var(--available-width)",
  "--aidex-popover-anchor-width": "var(--anchor-width)",
} as CSSProperties;

/** Whether the anchor of an open popover is scrolled or clipped out of view. */
function useAnchorHidden(open: boolean, anchorRef: RefObject<HTMLElement | null>): boolean {
  const [hidden, setHidden] = useState(false);
  useEffect(() => {
    const anchor = anchorRef.current;
    if (!open || !anchor) return;
    const observer = new IntersectionObserver((entries) => setHidden(!entries[entries.length - 1]!.isIntersecting));
    observer.observe(anchor);
    return () => {
      observer.disconnect();
      setHidden(false);
    };
  }, [open, anchorRef]);
  return hidden;
}

/** Tab from the anchor goes into the open popover, which is elsewhere in the page. */
function useTabFromAnchor(active: boolean, anchorRef: RefObject<HTMLElement | null>, contentRef: RefObject<HTMLElement | null>) {
  useEffect(() => {
    const anchor = anchorRef.current;
    if (!active || !anchor) return;
    const onKeyDown = (event: KeyboardEvent) => {
      const content = contentRef.current;
      if (event.key !== "Tab" || event.shiftKey || event.defaultPrevented || event.target !== anchor || !content) return;
      event.preventDefault();
      (tabbablesIn(content)[0] ?? content).focus({ preventScroll: true });
    };
    anchor.addEventListener("keydown", onKeyDown);
    return () => anchor.removeEventListener("keydown", onKeyDown);
  }, [active, anchorRef, contentRef]);
}

/**
 * Non-modal floating surface anchored to an element. It shows above everything, flips to stay on
 * screen, follows the anchor as it moves and hides while the anchor is out of view. It moves focus
 * inside on open, and closes on Escape (returning focus to the anchor), on a pointer press outside, or
 * when focus leaves it. The popups opened inside it answer Escape and outside presses first.
 */
export function Popover({
  open,
  onOpenChange,
  anchorRef,
  placement = "bottom-start",
  offset = 4,
  label,
  labelledBy,
  role = "dialog",
  initialFocusRef,
  autoFocus = true,
  matchAnchorWidth = false,
  container,
  id,
  className,
  children,
}: PopoverProps) {
  // The anchor may come later in the page than the popover, so its ref is read once both are there.
  const colors = useContext(PopupColors);
  const [mounted, setMounted] = useState(false);
  useEffect(() => setMounted(true), []);
  const anchorHidden = useAnchorHidden(open && mounted, anchorRef);
  const contentRef = useRef<HTMLDivElement>(null);
  useTabFromAnchor(open && mounted && autoFocus, anchorRef, contentRef);
  const finalFocus = useReturnFocus(open && autoFocus, contentRef, () => anchorRef.current);
  if (!mounted) return null;

  // Tab past either end leaves the popover as if it sat right after its anchor. UI SDK goes by what had
  // focus before, which is not the anchor when a shortcut or a press in WebKit opened the popover.
  const onKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    const [content, anchor, from] = [event.currentTarget, anchorRef.current, event.target as HTMLElement];
    if (event.key !== "Tab" || event.defaultPrevented || !autoFocus || !anchor || !content.contains(from)) return;
    const stops = tabbablesIn(content);
    if (event.shiftKey ? from !== content && from !== stops[0] : stops.length > 0 && from !== stops.at(-1)) return;
    event.preventDefault();
    if (event.shiftKey) anchor.focus({ preventScroll: true });
    else {
      const next = tabbableAfter(anchor, content);
      // With nothing after the anchor, closing returns focus to it.
      if (next) next.focus();
      else onOpenChange(false);
    }
  };

  const [side, align] = placement.split("-") as ["top" | "bottom", "start" | "end"];
  return (
    <BasePopover
      open={open}
      onOpenChange={(next, details) => {
        // The anchor toggles the popover itself, so a press on it, or focus going to it, is not outside.
        const target = details.event?.target;
        if (
          !next &&
          target instanceof Node &&
          details.reason !== "escape-key" &&
          (anchorRef.current?.contains(target) || inNotifications(target))
        ) {
          details.cancel();
          return;
        }
        onOpenChange(next);
      }}
    >
      <PopoverContent
        {...colors}
        // The part is a dialog named after its trigger; here the caller says what it is and names it.
        render={({ "aria-labelledby": _trigger, ...part }) => (
          <div {...part} role={role} aria-label={label} aria-labelledby={labelledBy} />
        )}
        ref={contentRef}
        id={id}
        onKeyDown={onKeyDown}
        side={side}
        align={align}
        sideOffset={offset}
        anchor={anchorRef.current}
        container={container ?? (autoFocus ? document.body : undefined)}
        initialFocus={autoFocus ? (initialFocusRef ? () => initialFocusRef.current : "auto") : "none"}
        finalFocus={autoFocus ? finalFocus : "none"}
        style={SIZES}
        className={cn(
          // On the screen before it is placed too, so content that scrolls itself into view, such as the
          // chosen row of a list, never scrolls the page to its end, where the popover is rendered.
          "fixed top-0 left-0 block w-auto max-w-(--available-width) min-w-(--aidex-popover-min-width) gap-0 overflow-auto p-0 max-h-(--available-height)",
          matchAnchorWidth && "w-(--anchor-width)",
          anchorHidden && "invisible",
          className,
        )}
        {...{ [LAYER_ATTRIBUTE]: "", "data-anchor-hidden": anchorHidden ? "" : undefined }}
      >
        {children}
      </PopoverContent>
    </BasePopover>
  );
}
