"use client";

import { cn } from "cn";
import type { ReactNode, Ref } from "react";
import { SidebarMenuButton, SidebarMenuItem } from "#components/ui/sidebar";
import { AlertTriangleIcon, PauseIcon, PinIcon, XCircleIcon } from "../icons/interface";
import { CheckCircleIcon } from "../icons/actions";
import { dragProps, type RowDrag } from "./rowDrag";
import { RowActions } from "./SidebarRow";

/** What the thread needs or is doing. The words say it; the icon and color only help the eye. */
export type ThreadStatus = {
  tone: "attention" | "working" | "paused" | "failed" | "finished";
  /** E.g. "Needs approval" or "Working for 42s". */
  label: string;
};

export type ThreadRowProps = {
  title: string;
  /** Shown under the title. A thread that is only waiting for the next message has none. */
  status?: ThreadStatus;
  /** Shown at the end of the row, e.g. "2h". `timeLabel` spells it out. */
  time?: string;
  timeLabel?: string;
  unread?: boolean;
  pinned?: boolean;
  /** The thread shown in the main region. */
  active?: boolean;
  onSelect: () => void;
  /** One small icon button that opens the thread's menu; it takes the place of the time while it shows. */
  menu?: ReactNode;
  /** Lets the row be dragged onto a `SidebarBranch` or `SidebarDrop` with an `onDrop`. The menu needs the same for the keyboard. */
  drag?: RowDrag;
  /** The button that opens the thread, e.g. to move the focus to it. */
  ref?: Ref<HTMLButtonElement>;
};

const TONES = {
  attention: { icon: <AlertTriangleIcon />, color: "text-(--aidex-color-warning)" },
  working: {
    icon: <span className="size-2 animate-pulse rounded-full bg-current" />,
    color: "text-accent-text",
  },
  paused: { icon: <PauseIcon />, color: "text-muted-foreground" },
  failed: { icon: <XCircleIcon />, color: "text-destructive" },
  finished: { icon: <CheckCircleIcon />, color: "text-(--aidex-color-success)" },
} as const;

/** A thread in the sidebar: its title, what it is doing in words, and whether it has news. */
export function ThreadRow({
  title,
  status,
  time,
  timeLabel,
  unread = false,
  pinned = false,
  active = false,
  onSelect,
  menu,
  drag,
  ref,
}: ThreadRowProps) {
  const tone = status && TONES[status.tone];
  return (
    <SidebarMenuItem {...dragProps(drag)}>
      <SidebarMenuButton
        ref={ref}
        type="button"
        isActive={active}
        aria-current={active ? "page" : undefined}
        className={cn(
          "h-auto min-h-(--aidex-row-md) cursor-pointer flex-col items-stretch justify-center gap-0 py-1.5 text-(length:--aidex-text-label) data-active:font-normal",
          menu != null && ROOM_FOR_ONE,
        )}
        onClick={onSelect}
      >
        <span className="flex min-w-0 items-center gap-(--aidex-space-1-5)">
          {pinned ? <PinIcon className="size-3! text-muted-foreground" title="Pinned" /> : null}
          <span className={cn("min-w-0 flex-1 truncate leading-(--aidex-leading-sm)", unread && "font-semibold")}>{title}</span>
          {unread ? <span className="size-1.5 shrink-0 rounded-full bg-primary" aria-hidden="true" /> : null}
          {time ? (
            <span
              className={cn(
                "shrink-0 text-(length:--aidex-text-2xs) text-muted-foreground tabular-nums",
                menu != null &&
                  "group-focus-within/menu-item:hidden group-hover/menu-item:hidden group-has-aria-expanded/menu-item:hidden [@media(hover:none)]:hidden",
              )}
            >
              <span aria-hidden="true">{time}</span>
              <span className="sr-only">{timeLabel ?? time}</span>
            </span>
          ) : null}
        </span>
        {status && tone ? (
          <span className={cn("flex min-w-0 items-center gap-(--aidex-space-1-5) text-xs", tone.color)}>
            <span className="inline-grid size-3 shrink-0 place-items-center [&_svg]:size-3!" aria-hidden="true">
              {tone.icon}
            </span>
            <span className="truncate">{status.label}</span>
          </span>
        ) : null}
        {unread ? <span className="sr-only">Unread</span> : null}
      </SidebarMenuButton>
      {menu != null ? <RowActions>{menu}</RowActions> : null}
    </SidebarMenuItem>
  );
}

const ROOM_FOR_ONE =
  "group-focus-within/menu-item:pr-[calc(var(--aidex-control-sm)+0.375rem)] group-hover/menu-item:pr-[calc(var(--aidex-control-sm)+0.375rem)] group-has-aria-expanded/menu-item:pr-[calc(var(--aidex-control-sm)+0.375rem)] [@media(hover:none)]:pr-[calc(var(--aidex-control-sm)+0.375rem)]";
