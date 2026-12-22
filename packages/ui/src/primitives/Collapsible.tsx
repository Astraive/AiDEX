"use client";

import { cn } from "cn";
import type { ComponentProps } from "react";
import {
  Collapsible as BaseCollapsible,
  CollapsibleContent,
  CollapsibleTrigger as BaseCollapsibleTrigger,
} from "#components/ui/collapsible";

export type CollapsibleProps = ComponentProps<typeof BaseCollapsible>;

/**
 * Shows and hides a panel. Compose a `CollapsibleTrigger` (use `render` to make a Button or a row the
 * trigger) and a `CollapsiblePanel`.
 */
export function Collapsible(props: CollapsibleProps) {
  return <BaseCollapsible {...props} />;
}

export type CollapsibleTriggerProps = Omit<ComponentProps<typeof BaseCollapsibleTrigger>, "className"> & {
  className?: string;
};

/** Toggles the panel; it carries `aria-expanded`, `aria-controls` and `data-open` or `data-closed`. */
export function CollapsibleTrigger({ className, ...props }: CollapsibleTriggerProps) {
  return <BaseCollapsibleTrigger {...props} className={cn("cursor-pointer", className)} />;
}

export type CollapsiblePanelProps = Omit<ComponentProps<typeof CollapsibleContent>, "className"> & {
  className?: string;
  /** Animates the height over 200ms (default true; never when motion is reduced). */
  animate?: boolean;
};

/**
 * The content. It stays in the page while closed and is found by the browser's find-in-page, which
 * opens it (`hidden="until-found"`), unless `hiddenUntilFound` or `keepMounted` say otherwise.
 */
export function CollapsiblePanel({
  className,
  animate = true,
  hiddenUntilFound = true,
  keepMounted = true,
  ...props
}: CollapsiblePanelProps) {
  return (
    <CollapsibleContent
      {...props}
      hiddenUntilFound={hiddenUntilFound}
      keepMounted={keepMounted}
      className={cn(
        "overflow-hidden",
        animate &&
          "h-(--collapsible-panel-height) transition-[height] duration-200 ease-(--aidex-ease) data-ending-style:h-0 data-starting-style:h-0",
        className,
      )}
    />
  );
}
