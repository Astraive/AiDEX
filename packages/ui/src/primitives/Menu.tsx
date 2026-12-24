"use client";

import { cn } from "cn";
import { useContext } from "react";
import type { ComponentProps, ComponentPropsWithRef, MouseEventHandler, ReactNode, RefObject } from "react";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "#components/ui/dropdown-menu";
import { Kbd } from "./Kbd";
import { PopupColors } from "./popupColors";
import { ignoreHeldKey, openerOf, returnFocusTo } from "./returnFocus";

export type MenuProps = ComponentProps<typeof DropdownMenu>;

/**
 * A menu of actions: arrow keys, Home/End and typeahead move the highlight, Enter or Space picks,
 * Escape and Tab close it, and focus returns to the trigger. A press outside only closes it and never
 * reaches what lies underneath.
 *
 * Compose `MenuTrigger` (use `render` to make an IconButton or Button the trigger) and `MenuPopup`
 * with `MenuItem`, `MenuGroup`, `MenuGroupLabel`, `MenuSeparator`, `MenuCheckboxItem`,
 * `MenuRadioGroup` / `MenuRadioItem` and `MenuSub` parts.
 */
export function Menu({ onOpenChange, ...props }: MenuProps) {
  return (
    <DropdownMenu
      {...props}
      onOpenChange={(next, details) => {
        if (!next) ignoreHeldKey();
        onOpenChange?.(next, details);
      }}
    />
  );
}

export type MenuTriggerProps = ComponentProps<typeof DropdownMenuTrigger>;

/** Opens the menu on press, or on ArrowDown / ArrowUp with the first or last item highlighted. */
export function MenuTrigger(props: MenuTriggerProps) {
  return <DropdownMenuTrigger {...props} />;
}

type ContentProps = ComponentProps<typeof DropdownMenuContent>;

export type MenuPopupProps = Omit<ContentProps, "className" | "anchor" | "finalFocus"> & {
  className?: string;
  /** Positions against another element than the trigger, e.g. when the menu has no `MenuTrigger`. */
  anchor?: RefObject<Element | null> | ContentProps["anchor"];
  /** Where focus goes on close. A function that returns `false` leaves focus that has moved on where it is. */
  finalFocus?: ContentProps["finalFocus"] | (() => HTMLElement | null | undefined | false);
};

const isRef = (anchor: MenuPopupProps["anchor"]): anchor is RefObject<Element | null> =>
  typeof anchor === "object" && anchor !== null && "current" in anchor;

function focusTarget(finalFocus: MenuPopupProps["finalFocus"]): ContentProps["finalFocus"] {
  if (finalFocus !== undefined && typeof finalFocus !== "function") return finalFocus;
  return () => {
    const target = finalFocus?.();
    if (target === false) return document.activeElement instanceof HTMLElement ? document.activeElement : null;
    return returnFocusTo(target ?? openerOf(document.activeElement));
  };
}

/** The floating list, on the `side` of the trigger that has room. It never grows past the viewport and scrolls when it would. */
export function MenuPopup({ className, anchor, finalFocus, ...props }: MenuPopupProps) {
  const colors = useContext(PopupColors);
  return (
    <DropdownMenuContent
      {...props}
      {...colors}
      anchor={isRef(anchor) ? anchor.current : anchor}
      finalFocus={focusTarget(finalFocus)}
      className={cn("w-auto max-w-[calc(100vw-2rem)] min-w-[max(var(--anchor-width),var(--aidex-popover-min-width))]", className)}
    />
  );
}

/** Icon, label, then what is pinned to the end. */
const ROW = "cursor-pointer gap-(--aidex-space-2) px-(--aidex-space-2) data-disabled:pointer-events-auto data-disabled:cursor-not-allowed";
const ICON = "inline-grid shrink-0 place-items-center text-muted-foreground";
const LABEL = "min-w-0 flex-1 truncate";

export type MenuItemProps = Omit<ComponentProps<typeof DropdownMenuItem>, "className" | "variant" | "inset" | "shortcut" | "onClick" | "children"> & {
  className?: string;
  children?: ReactNode;
  /** A 16px icon before the label. */
  icon?: ReactNode;
  /** A keyboard shortcut shown at the end, e.g. "Ctrl N". */
  shortcut?: ReactNode;
  tone?: "default" | "danger";
  /** Runs when the item is picked, from the pointer or the keyboard. */
  onClick?: MouseEventHandler<HTMLElement>;
};

/**
 * An action. A disabled item stays focusable and announced (with `aria-disabled`), so a reason can
 * be shown for it, but it cannot be picked.
 */
export function MenuItem({ className, icon, shortcut, tone = "default", disabled, onClick, children, ...props }: MenuItemProps) {
  const danger = tone === "danger";
  return (
    <DropdownMenuItem
      {...props}
      disabled={disabled}
      variant={danger ? "destructive" : "default"}
      onClick={disabled ? undefined : onClick}
      className={cn(ROW, className)}
    >
      {icon ? (
        <span className={cn(ICON, danger && "text-current")} aria-hidden="true">
          {icon}
        </span>
      ) : null}
      <span className={LABEL}>{children}</span>
      {shortcut ? <MenuShortcut>{shortcut}</MenuShortcut> : null}
    </DropdownMenuItem>
  );
}

export type MenuCheckboxItemProps = Omit<ComponentProps<typeof DropdownMenuCheckboxItem>, "className" | "inset" | "children"> & {
  className?: string;
  children?: ReactNode;
};

/** A toggle, with a check mark at the end while it is on. */
export function MenuCheckboxItem({ className, children, ...props }: MenuCheckboxItemProps) {
  return (
    <DropdownMenuCheckboxItem {...props} className={cn(ROW, "pr-8", className)}>
      <span className={LABEL}>{children}</span>
    </DropdownMenuCheckboxItem>
  );
}

export type MenuRadioGroupProps = ComponentProps<typeof DropdownMenuRadioGroup>;

/** A set of `MenuRadioItem`s with one value. */
export function MenuRadioGroup(props: MenuRadioGroupProps) {
  return <DropdownMenuRadioGroup {...props} />;
}

export type MenuRadioItemProps = Omit<ComponentProps<typeof DropdownMenuRadioItem>, "className" | "inset" | "children"> & {
  className?: string;
  children?: ReactNode;
};

/** One choice in a `MenuRadioGroup`, with a check mark at the end when chosen. */
export function MenuRadioItem({ className, children, ...props }: MenuRadioItemProps) {
  return (
    <DropdownMenuRadioItem {...props} className={cn(ROW, "pr-8", className)}>
      <span className={LABEL}>{children}</span>
    </DropdownMenuRadioItem>
  );
}

export type MenuGroupProps = ComponentProps<typeof DropdownMenuGroup>;

/** Groups related items; name it with a `MenuGroupLabel` inside. */
export function MenuGroup(props: MenuGroupProps) {
  return <DropdownMenuGroup {...props} />;
}

export type MenuGroupLabelProps = Omit<ComponentProps<typeof DropdownMenuLabel>, "className" | "inset"> & {
  className?: string;
};

export function MenuGroupLabel({ className, ...props }: MenuGroupLabelProps) {
  return <DropdownMenuLabel {...props} className={cn("px-(--aidex-space-2)", className)} />;
}

export type MenuSeparatorProps = { className?: string };

export function MenuSeparator({ className }: MenuSeparatorProps) {
  return <DropdownMenuSeparator className={className} />;
}

export type MenuShortcutProps = ComponentPropsWithRef<"kbd">;

/** A shortcut hint at the end of an item; hidden with the other key hints when they are turned off. */
export function MenuShortcut({ className, ...props }: MenuShortcutProps) {
  return <Kbd className={cn("ml-auto h-auto bg-transparent pr-0 pl-(--aidex-space-3)", className)} {...props} />;
}

export type MenuSubProps = ComponentProps<typeof DropdownMenuSub>;

/** A nested menu: put a `MenuSubTrigger` and a `MenuSubPopup` inside. */
export function MenuSub(props: MenuSubProps) {
  return <DropdownMenuSub {...props} />;
}

export type MenuSubTriggerProps = Omit<ComponentProps<typeof DropdownMenuSubTrigger>, "className" | "inset" | "children"> & {
  className?: string;
  children?: ReactNode;
  icon?: ReactNode;
};

/** The item that opens a submenu (ArrowRight, Enter, or hover), with a chevron at the end. */
export function MenuSubTrigger({ className, icon, children, ...props }: MenuSubTriggerProps) {
  return (
    <DropdownMenuSubTrigger {...props} className={cn(ROW, className)}>
      {icon ? (
        <span className={ICON} aria-hidden="true">
          {icon}
        </span>
      ) : null}
      <span className={LABEL}>{children}</span>
    </DropdownMenuSubTrigger>
  );
}

export type MenuSubPopupProps = Omit<ComponentProps<typeof DropdownMenuSubContent>, "className" | "side"> & {
  className?: string;
};

/** A submenu's list, beside its trigger and lined up with it. */
export function MenuSubPopup({ className, ...props }: MenuSubPopupProps) {
  const colors = useContext(PopupColors);
  return <DropdownMenuSubContent {...props} {...colors} className={cn("max-w-[calc(100vw-2rem)]", className)} />;
}
