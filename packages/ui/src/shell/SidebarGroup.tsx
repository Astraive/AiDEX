"use client";

import { cn } from "cn";
import { useId, type ReactNode } from "react";
import { SidebarGroup as BaseSidebarGroup, SidebarGroupLabel, SidebarMenu } from "#components/ui/sidebar";
import { ChevronRightIcon } from "../icons/interface";

export type SidebarGroupProps = {
  /** Without a title the list needs a `label`. */
  title?: string;
  /** Accessible name of a group without a title. */
  label?: string;
  /** Small icon buttons at the end of the title, e.g. "Add project". */
  actions?: ReactNode;
  /** With `onOpenChange` the title folds the group. */
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  /** Rows: `SidebarLink`, `SidebarBranch` or `ThreadRow`, or a `SidebarNote`. */
  children: ReactNode;
};

/** A titled list of rows in the sidebar. */
export function SidebarGroup({ title, label, actions, open = true, onOpenChange, children }: SidebarGroupProps) {
  const titleId = useId();
  const listId = useId();
  return (
    <BaseSidebarGroup
      role="group"
      aria-labelledby={title ? titleId : undefined}
      aria-label={title ? undefined : label}
      className="p-0"
    >
      {title ? (
        <div className="flex items-center">
          <SidebarGroupLabel
            render={onOpenChange ? <button type="button" /> : undefined}
            className={cn("min-w-0 flex-1 gap-(--aidex-space-1)", onOpenChange && "cursor-pointer hover:text-foreground")}
            {...(onOpenChange && {
              "aria-expanded": open,
              "aria-controls": open ? listId : undefined,
              onClick: () => onOpenChange(!open),
            })}
          >
            <span id={titleId} className="truncate">
              {title}
            </span>
            {onOpenChange ? <Disclosure open={open} /> : null}
          </SidebarGroupLabel>
          {actions ? <div className="flex shrink-0">{actions}</div> : null}
        </div>
      ) : null}
      {open ? (
        <SidebarMenu id={listId} className="gap-px">
          {children}
        </SidebarMenu>
      ) : null}
    </BaseSidebarGroup>
  );
}

/** The chevron of something that folds: it points down while open. */
export function Disclosure({ open }: { open: boolean }) {
  return (
    <ChevronRightIcon
      className={cn("size-3! shrink-0 text-muted-foreground transition-[rotate] duration-(--aidex-duration-fast)", open && "rotate-90")}
    />
  );
}

/** A quiet line in place of rows: nothing here yet, or why the rows are missing. */
export function SidebarNote({ children, tone = "muted" }: { children: ReactNode; tone?: "muted" | "danger" }) {
  return (
    <li
      className={cn(
        "px-(--aidex-space-2) py-(--aidex-space-1) text-xs wrap-anywhere",
        tone === "danger" ? "text-destructive" : "text-muted-foreground",
      )}
    >
      {tone === "danger" ? <span role="alert">{children}</span> : children}
    </li>
  );
}
