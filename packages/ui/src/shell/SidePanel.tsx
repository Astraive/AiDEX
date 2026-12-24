"use client";

import { useId, type ReactNode, type Ref } from "react";
import { MaximizeIcon, MinimizeIcon, XIcon } from "../icons/interface";
import { IconButton } from "../primitives/IconButton";
import { TabPanel, Tabs, type TabItem } from "../primitives/Tabs";

export type SidePanelProps<Value extends string> = {
  /** Accessible name of the region and of its tab list. */
  label: string;
  tabs: readonly TabItem<Value>[];
  value: Value;
  onValueChange: (value: Value) => void;
  /** The panel takes the whole main region. */
  expanded?: boolean;
  onExpandedChange?: (expanded: boolean) => void;
  onClose: () => void;
  /** Shown in the tooltip of the close button. */
  closeShortcut?: string;
  ref?: Ref<HTMLElement>;
  /** The selected tab's content. */
  children: ReactNode;
};

/** The panel beside a thread: tabs, a way to give it the whole main region, and a close button. */
export function SidePanel<Value extends string>({
  label,
  tabs,
  value,
  onValueChange,
  expanded = false,
  onExpandedChange,
  onClose,
  closeShortcut,
  ref,
  children,
}: SidePanelProps<Value>) {
  const tabsId = useId();
  return (
    <aside ref={ref} aria-label={label} className="flex min-h-0 flex-1 flex-col">
      <div className="flex min-h-(--aidex-topbar-height) shrink-0 items-center gap-(--aidex-space-2) border-b border-(--aidex-color-border-subtle) px-(--aidex-space-2)">
        <Tabs id={tabsId} label={label} items={tabs} value={value} onValueChange={onValueChange} className="flex-1" />
        <div className="flex shrink-0">
          {onExpandedChange ? (
            <IconButton
              size="sm"
              label={expanded ? "Show beside the thread" : "Use the full width"}
              icon={expanded ? <MinimizeIcon /> : <MaximizeIcon />}
              onClick={() => onExpandedChange(!expanded)}
            />
          ) : null}
          <IconButton size="sm" label="Close panel" icon={<XIcon />} shortcut={closeShortcut} onClick={onClose} />
        </div>
      </div>
      {/* The body is an `aidex-main` container like the main region, so page parts fit either. */}
      <div key={value} className="@container/aidex-main relative flex min-h-0 flex-1 flex-col overflow-y-auto">
        <TabPanel tabsId={tabsId} value={value} className="mx-auto min-h-full w-full max-w-(--aidex-page-max-width-wide) p-(--aidex-space-4) focus-visible:ring-inset focus-visible:ring-offset-0">
          {children}
        </TabPanel>
      </div>
    </aside>
  );
}
