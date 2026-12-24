"use client";

import { mergeProps } from "@ui-sdk/react/primitive";
import { cn } from "cn";
import {
  cloneElement,
  createContext,
  useContext,
  useEffect,
  useId,
  useMemo,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import { Kbd } from "#components/ui/kbd";
import { Tooltip as BaseTooltip, TooltipContent, TooltipTrigger } from "#components/ui/tooltip";
import { focusFollowsNavigationKey, trackNavigationKeys } from "./focusIntent";
import { PopupColors } from "./popupColors";

export type TooltipSide = "top" | "bottom" | "left" | "right" | "inline-start" | "inline-end";

type TriggerProps = { "aria-label"?: string; "aria-describedby"?: string; label?: unknown };

export type TooltipProps = {
  /** What the tooltip says. */
  content: ReactNode;
  /** The trigger: one element that accepts a ref and props, e.g. a button. */
  children: ReactElement<TriggerProps>;
  /** Preferred side; it flips when there is no room (default `top`). */
  side?: TooltipSide;
  /** Gap to the trigger in pixels (default 4). */
  sideOffset?: number;
  align?: "start" | "center" | "end";
  /** A keyboard shortcut shown after the text, e.g. "Ctrl B". Hidden when keyboard hints are off. */
  shortcut?: ReactNode;
  /** Shows nothing, e.g. while the trigger is disabled. */
  disabled?: boolean;
  /** Overrides the `TooltipProvider` open delay in milliseconds. */
  delay?: number;
  /**
   * Links the text as the trigger's description (`aria-describedby`). Defaults to true when the
   * content is text that differs from the trigger's `aria-label`, so a name is never read twice.
   */
  describe?: boolean;
  className?: string;
};

export type TooltipProviderProps = {
  children?: ReactNode;
  /** Open delay in milliseconds (default 600). */
  delay?: number;
  /** Close delay in milliseconds (default 0). */
  closeDelay?: number;
};

const Delays = createContext({ delay: 600, closeDelay: 0 });

/**
 * Sets the delays of the tooltips inside. Moving from one tooltip to the next shows it at once with
 * or without a provider.
 */
export function TooltipProvider({ children, delay = 600, closeDelay = 0 }: TooltipProviderProps) {
  const delays = useMemo(() => ({ delay, closeDelay }), [delay, closeDelay]);
  return <Delays.Provider value={delays}>{children}</Delays.Provider>;
}

/**
 * A short label shown on hover and keyboard focus. Focus shows it only when the user moved focus
 * there (Tab, an arrow key…), not when a script did, so the next Escape still reaches the surface
 * around it. It hides on a press and on Escape, and follows a trigger that scrolls. Text that only
 * repeats the trigger's accessible name stays visual.
 */
export function Tooltip({
  content,
  children,
  side = "top",
  sideOffset = 4,
  align = "center",
  shortcut,
  disabled = false,
  delay,
  describe,
  className,
}: TooltipProps) {
  const descriptionId = useId();
  const delays = useContext(Delays);
  // The popup is in the page only while it shows, so a long list of rows does not carry one each.
  const colors = useContext(PopupColors);
  const [mounted, setMounted] = useState(false);
  useEffect(trackNavigationKeys, []);

  // The trigger's accessible name: its `aria-label`, or the `label` an IconButton turns into one.
  const label = children.props["aria-label"] ?? children.props.label;
  const described = describe ?? (typeof content === "string" && content !== label);
  const describedBy = cn(children.props["aria-describedby"], described && descriptionId) || undefined;

  return (
    <>
      <BaseTooltip
        disabled={disabled}
        delay={delay ?? delays.delay}
        closeDelay={delays.closeDelay}
        onOpenChange={(open, details) => {
          if (open && details.reason === "trigger-focus" && !focusFollowsNavigationKey(performance.now())) details.cancel();
          else if (open) setMounted(true);
        }}
        onOpenChangeComplete={(open) => {
          if (!open) setMounted(false);
        }}
      >
        <TooltipTrigger
          // The links to the popup are dropped: it is not always there, and `described` decides them.
          render={({ "aria-labelledby": _name, "aria-describedby": _description, type: _type, "data-slot": _slot, ...part }) =>
            cloneElement(children, { ...mergeProps(part, children.props), "aria-describedby": describedBy })
          }
        />
        {mounted ? (
          <TooltipContent
            {...colors}
            side={side}
            sideOffset={sideOffset}
            align={align}
            className={cn("max-w-(--aidex-tooltip-max-width) font-medium wrap-anywhere", className)}
          >
            <span className="min-w-0">{content}</span>
            {shortcut ? <Kbd>{shortcut}</Kbd> : null}
          </TooltipContent>
        ) : null}
      </BaseTooltip>
      {described ? (
        <span id={descriptionId} hidden>
          {content}
        </span>
      ) : null}
    </>
  );
}
