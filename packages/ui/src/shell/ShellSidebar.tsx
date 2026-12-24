"use client";

import { useRef, type ReactNode } from "react";
import {
  Sidebar,
  SidebarContent,
  SidebarContext,
  SidebarFooter as BaseSidebarFooter,
  SidebarHeader,
  type SidebarContextProps,
} from "#components/ui/sidebar";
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

/** The app's one sidebar: a header, a scrolling list of groups, and a footer. */
export function ShellSidebar({ label, header, footer, children }: ShellSidebarProps) {
  const bodyRef = useRef<HTMLDivElement>(null);
  useOverflowEdges(bodyRef, "y");
  return (
    <SidebarContext.Provider value={EXPANDED}>
      <Sidebar
        collapsible="none"
        role="navigation"
        aria-label={label}
        className="w-full border-r border-(--aidex-color-border-subtle) select-none"
      >
        {header ? <SidebarHeader className="shrink-0 gap-0 pt-0">{header}</SidebarHeader> : null}
        <SidebarContent
          ref={bodyRef}
          className="gap-(--aidex-space-2) px-(--aidex-space-2) pb-(--aidex-space-3) data-overflow-end:mask-b-from-[calc(100%-1rem)] data-overflow-start:mask-t-from-[calc(100%-1rem)]"
        >
          {children}
        </SidebarContent>
        {footer ? (
          <BaseSidebarFooter className="shrink-0 border-t border-(--aidex-color-border-subtle)">{footer}</BaseSidebarFooter>
        ) : null}
      </Sidebar>
    </SidebarContext.Provider>
  );
}

export type SidebarTitleProps = {
  /** The brand, or a way back. */
  children: ReactNode;
  /** Small icon buttons at the end of the row. */
  actions?: ReactNode;
};

/** The first row of the sidebar, as tall as the header of the main region beside it. */
export function SidebarTitle({ children, actions }: SidebarTitleProps) {
  return (
    <div className="flex min-h-(--aidex-topbar-height) items-center gap-(--aidex-space-2) pl-(--aidex-space-2)">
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
