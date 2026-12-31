"use client";

import { cn } from "cn";
import { useId, type ReactNode, type Ref } from "react";
import { SidebarMenu, SidebarMenuButton, SidebarMenuItem } from "#components/ui/sidebar";
import { AlertTriangleIcon } from "../icons/interface";
import { Kbd } from "../primitives/Kbd";
import { useRowDrop } from "./rowDrag";
import { Disclosure } from "./SidebarGroup";

export type SidebarLinkProps = {
  label: string;
  icon?: ReactNode;
  /** The page shown now. */
  active?: boolean;
  onSelect: () => void;
  /** A keyboard shortcut shown at the end, e.g. "Ctrl+N"; hidden with the other key hints. */
  shortcut?: string;
  /** Trailing count, e.g. approvals waiting; none is shown for 0. `countLabel` says what it counts. */
  count?: number;
  countLabel?: string;
  ref?: Ref<HTMLButtonElement>;
};

/** A row that opens a page or runs an action. */
export function SidebarLink({
  label,
  icon,
  active = false,
  onSelect,
  shortcut,
  count,
  countLabel,
  ref,
}: SidebarLinkProps) {
  return (
    <SidebarMenuItem>
      <SidebarMenuButton
        ref={ref}
        type="button"
        isActive={active}
        aria-current={active ? "page" : undefined}
        className="cursor-pointer data-active:font-normal [&>svg]:text-muted-foreground data-active:[&>svg]:text-accent-text"
        onClick={onSelect}
      >
        {icon}
        <span className="min-w-0 flex-1 truncate">{label}</span>
        {count ? (
          <span className="min-w-(--aidex-badge-height-sm) shrink-0 rounded-full bg-secondary px-(--aidex-space-1) text-center text-(length:--aidex-text-2xs) leading-(--aidex-badge-height-sm) text-secondary-foreground tabular-nums">
            {count}
            {countLabel ? <span className="sr-only"> {countLabel}</span> : null}
          </span>
        ) : null}
        {shortcut ? <Kbd>{shortcut}</Kbd> : null}
      </SidebarMenuButton>
    </SidebarMenuItem>
  );
}

/**
 * Icon buttons or a menu at the end of a row. They show on hover, while the row holds focus, while a
 * menu opened from them is open, and always where nothing can hover.
 */
export function RowActions({ children }: { children: ReactNode }) {
  return (
    <div className="absolute top-[calc((var(--aidex-row-md)-var(--aidex-control-sm))/2)] right-(--aidex-space-0-5) flex opacity-0 transition-opacity duration-(--aidex-duration-fast) group-focus-within/menu-item:opacity-100 group-hover/menu-item:opacity-100 has-aria-expanded:opacity-100 [@media(hover:none)]:opacity-100">
      {children}
    </div>
  );
}

export type SidebarBranchProps = {
  label: string;
  icon?: ReactNode;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** Holds what the main region shows; the row stands out while it is folded. */
  active?: boolean;
  /** A short state in words, e.g. "Unavailable". */
  note?: string;
  /** What something in it needs, e.g. "Needs approval", under the name. Pass it while folded: unfolded, that row says so. */
  attention?: string;
  /** At most two small icon buttons, one of them a menu; see `RowActions`. */
  actions?: ReactNode;
  /** Takes the row that is being dragged, dropped on the branch or anything in it. Set it only while it can. */
  onDrop?: () => void;
  /** `ThreadRow`s, shown indented while open. */
  children: ReactNode;
  /** The button that folds it, e.g. to move the focus to it. */
  ref?: Ref<HTMLButtonElement>;
};

/** A project or space: a row that unfolds the threads in it. */
export function SidebarBranch({
  label,
  icon,
  open,
  onOpenChange,
  active = false,
  note,
  attention,
  actions,
  onDrop,
  children,
  ref,
}: SidebarBranchProps) {
  const listId = useId();
  const drop = useRowDrop(onDrop);
  return (
    <li className={cn(onDrop && DROP, drop.over && DROP_OVER)} {...drop.handlers}>
      <div className="group/menu-item relative">
        <SidebarMenuButton
          ref={ref}
          type="button"
          isActive={active && !open}
          aria-expanded={open}
          aria-controls={open ? listId : undefined}
          className={cn(
            "cursor-pointer data-active:font-normal",
            attention && "h-auto min-h-(--aidex-row-md) flex-col items-stretch justify-center gap-0 py-1.5",
            actions != null && ROOM_FOR_TWO,
          )}
          onClick={() => onOpenChange(!open)}
        >
          <span className="flex min-w-0 items-center gap-(--aidex-space-2) [&>svg]:text-muted-foreground">
            {icon}
            <span className="min-w-0 truncate">{label}</span>
            {note ? <span className="shrink-0 text-(length:--aidex-text-xs) text-muted-foreground">{note}</span> : null}
            <Disclosure open={open} />
          </span>
          {attention ? (
            // Under the name, as in a `ThreadRow`: beside it, a name of ten letters would be cut.
            <span className="flex min-w-0 items-center gap-(--aidex-space-1-5) pl-(--aidex-space-6) text-xs text-(--aidex-color-warning)">
              <AlertTriangleIcon className="size-3!" aria-hidden="true" />
              <span className="truncate">{attention}</span>
            </span>
          ) : null}
        </SidebarMenuButton>
        {actions != null ? <RowActions>{actions}</RowActions> : null}
      </div>
      {open ? (
        <SidebarMenu id={listId} aria-label={label} className="mt-px gap-px pb-(--aidex-space-1) pl-(--aidex-space-3-5)">
          {children}
        </SidebarMenu>
      ) : null}
    </li>
  );
}

export type SidebarDropProps = {
  /** What dropping a row here does, e.g. "Remove from space". */
  label: string;
  icon?: ReactNode;
  onDrop: () => void;
};

/** A place to drop a row, shown only while one that it takes is being dragged. */
export function SidebarDrop({ label, icon, onDrop }: SidebarDropProps) {
  const drop = useRowDrop(onDrop);
  return (
    <li
      className={cn(
        "flex min-h-(--aidex-row-md) items-center gap-(--aidex-space-2) px-(--aidex-space-2) text-(length:--aidex-text-label) text-muted-foreground [&>svg]:size-4 [&>svg]:shrink-0",
        DROP,
        drop.over && DROP_OVER,
      )}
      {...drop.handlers}
    >
      {icon}
      <span className="min-w-0 truncate">{label}</span>
    </li>
  );
}

/** Where a dragged row can go, and where it goes when it is let go now. */
const DROP = "rounded-md outline-1 -outline-offset-1 outline-dashed outline-input";
const DROP_OVER = "bg-(--aidex-color-accent-soft) outline-2 outline-solid outline-primary";

/** While the row's two actions show, the name keeps clear of them. */
const ROOM_FOR_TWO =
  "group-focus-within/menu-item:pr-[calc(2*var(--aidex-control-sm)+0.375rem)] group-hover/menu-item:pr-[calc(2*var(--aidex-control-sm)+0.375rem)] [@media(hover:none)]:pr-[calc(2*var(--aidex-control-sm)+0.375rem)]";
