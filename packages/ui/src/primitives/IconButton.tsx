"use client";

import { cn } from "cn";
import { useId, type ComponentPropsWithRef, type ReactNode } from "react";
import { Button as BaseButton } from "#components/ui/button";
import { pressHandler } from "./Button";
import { Tooltip, type TooltipSide } from "./Tooltip";
import { EASED, TOUCH_TARGET } from "./touchTarget";

export type IconButtonVariant = "ghost" | "soft" | "solid" | "primary";
export type IconButtonSize = "sm" | "md" | "lg" | "xl";

export type IconButtonProps = Omit<ComponentPropsWithRef<"button">, "children"> & {
  /** Accessible name, also the tooltip unless `tooltip` or `title` says otherwise. */
  label: string;
  icon: ReactNode;
  variant?: IconButtonVariant;
  size?: IconButtonSize;
  shape?: "rounded" | "circle";
  /** Highlights the button as the current selection, e.g. the active navigation destination. */
  selected?: boolean;
  /** Tooltip content (default `label`); `false` shows none. */
  tooltip?: ReactNode | false;
  /** Preferred tooltip side (default `top`), e.g. `right` in a vertical rail. */
  tooltipSide?: TooltipSide;
  /** Gap between the button and its tooltip in pixels (default 4). */
  tooltipSideOffset?: number;
  /** A keyboard shortcut shown in the tooltip, e.g. "Ctrl B". */
  shortcut?: ReactNode;
  /**
   * Shown as the tooltip, never as a native `title` attribute: a reason the action is unavailable,
   * for example. Text other than the label is also linked as the button's description.
   */
  title?: string;
};

/** `solid` is a neutral fill that doubles as the idle look of a primary action, so it never dims. */
const VARIANTS = {
  ghost: { variant: "ghost", className: "dark:hover:bg-muted dark:aria-expanded:bg-muted" },
  soft: { variant: "secondary", className: "hover:bg-(--aidex-color-surface-stronger)" },
  solid: {
    variant: "secondary",
    className: "bg-(--aidex-color-surface-stronger) hover:bg-(--aidex-color-surface-stronger) disabled:opacity-100",
  },
  primary: { variant: "default", className: "disabled:opacity-100" },
} as const;

/** Upstream has no 40px size. */
const SIZES = {
  sm: { size: "icon-sm", className: "" },
  md: { size: "icon", className: "" },
  lg: { size: "icon-lg", className: "[&_svg:not([class*='size-'])]:size-(--aidex-icon-lg)" },
  xl: { size: "icon-lg", className: "size-(--aidex-control-xl) [&_svg:not([class*='size-'])]:size-(--aidex-icon-xl)" },
} as const;

const SELECTED =
  "bg-(--aidex-color-accent-soft) text-accent-text hover:bg-(--aidex-color-accent-soft) hover:text-accent-text dark:hover:bg-(--aidex-color-accent-soft)";

/**
 * A square or round button that shows only an icon. Its label is the accessible name and the
 * tooltip (shown on hover and keyboard focus). Refs and other props reach the `<button>`, so it can
 * be a menu or popover trigger.
 */
export function IconButton({
  label,
  icon,
  variant = "ghost",
  size = "md",
  shape = "rounded",
  selected = false,
  onClick,
  className,
  tooltip,
  tooltipSide,
  tooltipSideOffset,
  shortcut,
  title,
  ...props
}: IconButtonProps) {
  const descriptionId = useId();
  const content = tooltip === false ? null : (title ?? tooltip ?? label);
  // A caller's description wins; otherwise text beyond the name (e.g. a disabled reason) describes it.
  const describe = typeof content === "string" && content !== label && !props["aria-describedby"];
  const button = (
    <BaseButton
      variant={VARIANTS[variant].variant}
      size={SIZES[size].size}
      aria-label={label}
      className={cn(
        "cursor-pointer aria-disabled:cursor-not-allowed aria-disabled:opacity-50",
        EASED,
        TOUCH_TARGET,
        VARIANTS[variant].className,
        SIZES[size].className,
        shape === "circle" && "rounded-full",
        selected && SELECTED,
        className,
      )}
      {...props}
      onClick={pressHandler(onClick)}
      aria-describedby={describe ? descriptionId : props["aria-describedby"]}
    >
      {icon}
      {describe ? (
        <span id={descriptionId} hidden>
          {content}
        </span>
      ) : null}
    </BaseButton>
  );
  if (content === null || content === undefined || content === "") return button;
  return (
    <Tooltip
      content={content}
      side={tooltipSide}
      sideOffset={tooltipSideOffset}
      shortcut={shortcut}
      disabled={props.disabled}
      describe={false}
    >
      {button}
    </Tooltip>
  );
}
