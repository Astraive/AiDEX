"use client";

import { useRef, type ReactNode } from "react";
import {
  Sidebar,
  SidebarContent,
  SidebarContext,
  SidebarFooter as BaseSidebarFooter,
  SidebarHeader,
  SidebarMenuButton,
  type SidebarContextProps,
} from "#components/ui/sidebar";
import { StatusDot, type StatusDotTone } from "../primitives/StatusDot";
import { useOverflowEdges } from "../utils/useOverflowEdges";

/** `ShellFrame` decides whether the sidebar shows; its parts only need to know that they are expanded. */
const EXPANDED: SidebarContextProps = {
  state: "expanded",
  open: true,
  setOpen: () => undefined,
  openMobile: false,
  setOpenMobile: () => undefined,
  isMobile: false,
  toggleSidebar: () => undefined,
};

export type ShellSidebarProps = {
  /** Accessible name of the navigation landmark. */
  label: string;
  /** Fixed at the top: a `SidebarTitle` and the first actions. */
  header?: ReactNode;
  /** Fixed at the bottom, usually a `SidebarFooter`. */
  footer?: ReactNode;
  /** `SidebarGroup`s; they scroll, fading at an edge that hides more. */
  children: ReactNode;
};

/**
 * The app's one sidebar: a header, a scrolling list of groups, and a footer. In a window too short for
 * that, e.g. at 200% zoom, the header scrolls away with the list.
 */
export function ShellSidebar({ label, header, footer, children }: ShellSidebarProps) {
  const bodyRef = useRef<HTMLDivElement>(null);
  useOverflowEdges(bodyRef, "y");
  return (
    <SidebarContext.Provider value={EXPANDED}>
      <Sidebar
        collapsible="none"
        role="navigation"
        aria-label={label}
        className="w-full border-r border-(--aidex-color-border-subtle) select-none [@media(max-height:480px)]:overflow-y-auto [@media(max-height:480px)]:scroll-pb-20"
      >
        {header ? <SidebarHeader className="shrink-0 gap-0 pt-0">{header}</SidebarHeader> : null}
        <SidebarContent
          ref={bodyRef}
          className="gap-(--aidex-space-2) px-(--aidex-space-2) pb-(--aidex-space-3) data-overflow-end:mask-b-from-[calc(100%-1rem)] data-overflow-start:mask-t-from-[calc(100%-1rem)] [@media(max-height:480px)]:flex-none [@media(max-height:480px)]:overflow-visible"
        >
          {children}
        </SidebarContent>
        {footer ? (
          <BaseSidebarFooter className="shrink-0 border-t border-(--aidex-color-border-subtle) [@media(max-height:480px)]:sticky [@media(max-height:480px)]:bottom-0 [@media(max-height:480px)]:mt-auto [@media(max-height:480px)]:bg-sidebar">
            {footer}
          </BaseSidebarFooter>
        ) : null}
      </Sidebar>
    </SidebarContext.Provider>
  );
}

export type SidebarTitleProps = {
  /** The brand, or a `SidebarLink` that leads back. */
  children: ReactNode;
  /** Small icon buttons at the end of the row. */
  actions?: ReactNode;
};

/** The first row of the sidebar, as tall as the header of the main region beside it. */
export function SidebarTitle({ children, actions }: SidebarTitleProps) {
  return (
    <div className="flex min-h-(--aidex-topbar-height) items-center gap-(--aidex-space-2) not-has-[ul]:pl-(--aidex-space-2)">
      <div className="min-w-0 flex-1">{children}</div>
      {actions ? <div className="flex shrink-0">{actions}</div> : null}
    </div>
  );
}

export type SidebarFooterProps = {
  /** What the footer is about, e.g. the drive's name and state. */
  children: ReactNode;
  /** Small icon buttons at the end of the row. */
  actions?: ReactNode;
};

/** The last row of the sidebar. */
export function SidebarFooter({ children, actions }: SidebarFooterProps) {
  return (
    <div className="flex items-center gap-(--aidex-space-1)">
      <div className="min-w-0 flex-1">{children}</div>
      {actions ? <div className="flex shrink-0">{actions}</div> : null}
    </div>
  );
}

export type SidebarStatusProps = {
  /** What it is about, e.g. the drive's name. */
  label: string;
  /** Its state in words. */
  detail: string;
  tone: StatusDotTone;
  /** Opens the details. */
  onSelect: () => void;
};

/** Two lines in the footer: a name and its state, which open the details. */
export function SidebarStatus({ label, detail, tone, onSelect }: SidebarStatusProps) {
  return (
    <SidebarMenuButton
      type="button"
      className="h-auto cursor-pointer flex-col items-stretch gap-0 py-1 text-(length:--aidex-text-label)"
      onClick={onSelect}
    >
      <span className="truncate leading-(--aidex-leading-sm)">{label}</span>
      <span className="flex min-w-0 items-center gap-(--aidex-space-1-5) text-xs text-muted-foreground">
        <StatusDot tone={tone} size="sm" />
        <span className="truncate">{detail}</span>
      </span>
    </SidebarMenuButton>
  );
}
