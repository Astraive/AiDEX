"use client";

import { ScrollArea as BaseScrollArea, ScrollAreaCorner, ScrollAreaViewport } from "@ui-sdk/react/scroll-area";
import { cn } from "cn";
import type { ComponentPropsWithRef, ReactNode, Ref } from "react";
import { ScrollBar } from "#components/ui/scroll-area";

export type ScrollAreaProps = Omit<ComponentPropsWithRef<"div">, "children"> & {
  children?: ReactNode;
  /** Which axes scroll (default `vertical`). */
  orientation?: "vertical" | "horizontal" | "both";
  /** Fades content out over 24px at an edge that hides more of it (default true). */
  fade?: boolean;
  /** Applied to the scrolling viewport, e.g. for padding; the root takes `className`. */
  viewportClassName?: string;
  viewportRef?: Ref<HTMLDivElement>;
  /**
   * Overrides the viewport's Tab stop. By default Tab stops at a viewport that overflows and holds
   * nothing else to focus, so the keyboard can scroll it.
   */
  viewportTabIndex?: number;
};

/** The root says how far each edge is scrolled; the variables are not inherited unless asked for. */
const FADE_Y =
  "[--scroll-area-overflow-y-end:inherit] [--scroll-area-overflow-y-start:inherit] mask-t-from-[calc(100%-min(1.5rem,var(--scroll-area-overflow-y-start,0px)))] mask-b-from-[calc(100%-min(1.5rem,var(--scroll-area-overflow-y-end,0px)))]";
const FADE_X =
  "[--scroll-area-overflow-x-end:inherit] [--scroll-area-overflow-x-start:inherit] mask-l-from-[calc(100%-min(1.5rem,var(--scroll-area-overflow-x-start,0px)))] mask-r-from-[calc(100%-min(1.5rem,var(--scroll-area-overflow-x-end,0px)))]";
/** Overlay bars: no layout width, shown while hovering or scrolling. */
const BAR = "p-px opacity-0 transition-opacity duration-150 data-horizontal:h-2 data-vertical:w-2 data-visible:opacity-100";

/**
 * A scroll container with thin overlay scrollbars (they take no layout width and show on hover or
 * while scrolling) and edge fades. It fills its parent: give the parent a height or a max-height.
 */
export function ScrollArea({
  children,
  orientation = "vertical",
  fade = true,
  className,
  viewportClassName,
  viewportRef,
  viewportTabIndex,
  ...rootProps
}: ScrollAreaProps) {
  const vertical = orientation !== "horizontal";
  const horizontal = orientation !== "vertical";
  return (
    <BaseScrollArea
      {...rootProps}
      type="hover"
      className={cn(
        "relative flex max-h-[inherit] min-h-0 min-w-0 flex-auto flex-col overflow-hidden rounded-[inherit]",
        className,
      )}
    >
      <ScrollAreaViewport
        ref={viewportRef}
        {...(viewportTabIndex === undefined ? null : { tabIndex: viewportTabIndex })}
        className={cn(
          "max-h-[inherit] min-h-0 flex-auto overscroll-contain rounded-[inherit] outline-none focus-visible:mask-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset",
          fade && vertical && FADE_Y,
          fade && horizontal && FADE_X,
          viewportClassName,
        )}
      >
        {children}
      </ScrollAreaViewport>
      {vertical ? <ScrollBar className={BAR} /> : null}
      {horizontal ? <ScrollBar orientation="horizontal" className={BAR} /> : null}
      {vertical && horizontal ? <ScrollAreaCorner /> : null}
    </BaseScrollArea>
  );
}
