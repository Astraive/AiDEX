"use client";

import { cn } from "cn";
import { useEffect, useRef, type ReactNode } from "react";
import { Tabs as BaseTabs, TabsList, TabsTrigger } from "#components/ui/tabs";
import { useOverflowEdges } from "../utils/useOverflowEdges";

export type TabItem<Value extends string> = {
  value: Value;
  label: string;
  icon?: ReactNode;
  count?: number;
  /** Shown and reachable with the arrow keys, but not selectable. */
  disabled?: boolean;
};

export type TabsProps<Value extends string> = {
  /** Base id linking each tab to its `TabPanel`. */
  id: string;
  /** Accessible name for the tab list. */
  label: string;
  items: readonly TabItem<Value>[];
  value: Value;
  onValueChange: (value: Value) => void;
  /** `pill` for in-page view switches; `underline` for top-level page sections. */
  variant?: "pill" | "underline";
  className?: string;
};

/** Room kept between a revealed tab and the list edge, so it clears the 24px overflow fade. */
const REVEAL_MARGIN = 24;

export const tabId = (tabsId: string, value: string) => `${tabsId}-tab-${value}`;
export const tabPanelId = (tabsId: string, value: string) => `${tabsId}-panel-${value}`;

/**
 * Scrolls the list sideways just enough to show the tab. Unlike `scrollIntoView`, it never scrolls
 * an ancestor, so selecting a tab cannot move the page.
 */
function revealTab(list: HTMLElement, tab: HTMLElement) {
  if (list.scrollWidth <= list.clientWidth) return;
  const listBox = list.getBoundingClientRect();
  const tabBox = tab.getBoundingClientRect();
  const margin = Math.min(REVEAL_MARGIN, Math.max(0, (listBox.width - tabBox.width) / 2));
  if (tabBox.left < listBox.left + margin) list.scrollLeft -= listBox.left + margin - tabBox.left;
  else if (tabBox.right > listBox.right - margin) list.scrollLeft += tabBox.right - (listBox.right - margin);
}

/** The list scrolls, which clips anything outside it, so the ring and the underline stay inside the tab. */
const TAB = "flex-none cursor-pointer focus-visible:ring-inset focus-visible:outline-none";
/** The count sits on the tab's own fill. */
const COUNT =
  "min-w-(--aidex-badge-height-sm) rounded-full bg-secondary px-(--aidex-space-1) text-center text-(length:--aidex-text-2xs) leading-(--aidex-badge-height-sm) text-(--aidex-color-text-secondary)";

/**
 * Tab list with arrow keys, Home and End, and automatic activation. A list too wide for its container
 * scrolls sideways with fades at the cut-off edges, and keeps the selected tab in view.
 */
export function Tabs<Value extends string>({
  id,
  label,
  items,
  value,
  onValueChange,
  variant = "pill",
  className,
}: TabsProps<Value>) {
  const listRef = useRef<HTMLDivElement | null>(null);
  useOverflowEdges(listRef, "x");

  useEffect(() => {
    const list = listRef.current;
    const tab = list?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]');
    if (list && tab) revealTab(list, tab);
  }, [value]);

  const underline = variant === "underline";
  return (
    <BaseTabs
      value={value}
      onValueChange={(next) => {
        if (next !== null) onValueChange(next as Value);
      }}
      className={cn("max-w-full min-w-0", className)}
    >
      <TabsList
        ref={listRef}
        aria-label={label}
        variant={underline ? "line" : "default"}
        className={cn(
          "no-scrollbar max-w-full justify-start overflow-x-auto select-none data-overflow-end:mask-r-from-[calc(100%-1.5rem)] data-overflow-start:mask-l-from-[calc(100%-1.5rem)]",
          underline && "w-full border-b border-(--aidex-color-border-subtle) p-0 group-data-horizontal/tabs:h-(--aidex-control-lg)",
        )}
      >
        {items.map((item) => (
          <TabsTrigger
            key={item.value}
            value={item.value}
            disabled={item.disabled}
            id={tabId(id, item.value)}
            // The panels are rendered on their own, so the link to the shown one is made by id.
            aria-controls={item.value === value ? tabPanelId(id, item.value) : undefined}
            className={cn(
              TAB,
              underline
                ? "h-full group-data-horizontal/tabs:after:bottom-0 group-data-horizontal/tabs:after:bg-primary"
                : "px-(--aidex-control-pad-x-sm)",
            )}
          >
            {item.icon}
            {item.label}
            {item.count === undefined ? null : <span className={COUNT}>{item.count}</span>}
          </TabsTrigger>
        ))}
      </TabsList>
    </BaseTabs>
  );
}

export type TabPanelProps = {
  /** The `id` passed to the matching `Tabs`. */
  tabsId: string;
  /** Value of the tab this panel belongs to; render only the selected panel. */
  value: string;
  children: ReactNode;
  className?: string;
};

export function TabPanel({ tabsId, value, children, className }: TabPanelProps) {
  return (
    <div
      role="tabpanel"
      id={tabPanelId(tabsId, value)}
      aria-labelledby={tabId(tabsId, value)}
      tabIndex={0}
      className={cn("rounded-sm outline-none focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:ring-offset-4 focus-visible:ring-offset-background", className)}
    >
      {children}
    </div>
  );
}
