"use client";

import { SegmentedControl as BaseSegmentedControl, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { cn } from "cn";
import type { KeyboardEvent } from "react";

export type SegmentedOption<Value extends string> = { value: Value; label: string };

export type SegmentedControlProps<Value extends string> = {
  /** Accessible name for the group. */
  label: string;
  options: readonly SegmentedOption<Value>[];
  /** The checked option; a value outside `options` checks none of them. */
  value: Value;
  onValueChange: (value: Value) => void;
  /** `sm` for compact filter bars. */
  size?: "sm" | "md";
  /** Disables every option: the group is skipped by Tab and ignores clicks and arrow keys. */
  disabled?: boolean;
  className?: string;
};

/** Home and End choose the first and the last option. UI SDK moves the choice with the arrow keys alone. */
function chooseEnd(event: KeyboardEvent<HTMLElement>) {
  if ((event.key !== "Home" && event.key !== "End") || event.altKey || event.ctrlKey || event.metaKey) return;
  const options = event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="radio"]');
  const option = options[event.key === "Home" ? 0 : options.length - 1];
  event.preventDefault();
  option.focus();
  option.click();
}

/** Single-choice switch with radio-group semantics; arrow keys, Home and End move the choice. */
export function SegmentedControl<Value extends string>({
  label,
  options,
  value,
  onValueChange,
  size = "md",
  disabled = false,
  className,
}: SegmentedControlProps<Value>) {
  return (
    <BaseSegmentedControl
      aria-label={label}
      disabled={disabled}
      value={value}
      onValueChange={(next) => {
        if (next !== null) onValueChange(next as Value);
      }}
      onKeyDown={chooseEnd}
      className={cn(
        "inline-flex max-w-full items-stretch gap-0.5 rounded-lg bg-muted p-0.5 text-sm select-none data-disabled:opacity-50",
        size === "sm" ? "h-(--aidex-control-sm) text-(length:--aidex-text-xs)" : "h-(--aidex-control-md)",
        className,
      )}
    >
      {options.map((option) => (
        // Options share any extra width when a layout stretches the group (e.g. a stacked settings row).
        <SegmentedControlItem
          key={option.value}
          value={option.value}
          className={cn(
            "min-w-0 flex-auto cursor-pointer truncate rounded-md border border-transparent font-medium text-muted-foreground transition-colors outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50 data-checked:border-input data-checked:bg-background data-checked:text-foreground data-checked:shadow-sm data-disabled:pointer-events-none dark:data-checked:bg-input/30",
            size === "sm" ? "px-(--aidex-control-pad-x-sm)" : "px-(--aidex-control-pad-x)",
          )}
        >
          {option.label}
        </SegmentedControlItem>
      ))}
    </BaseSegmentedControl>
  );
}
