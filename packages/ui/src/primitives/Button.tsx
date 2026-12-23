"use client";

import { cn } from "cn";
import type { ComponentPropsWithRef, MouseEvent, MouseEventHandler, ReactNode } from "react";
import { Button as BaseButton } from "#components/ui/button";
import { EASED, TOUCH_TARGET } from "./touchTarget";

export type ButtonVariant = "primary" | "tonal" | "raised" | "outline" | "ghost" | "danger";
export type ButtonSize = "sm" | "md" | "lg" | "xl";

export type ButtonProps = ComponentPropsWithRef<"button"> & {
  /** `danger` is for an action that deletes or cannot be undone. */
  variant?: ButtonVariant;
  /** Heights follow the control tokens: `sm` 28, `md` 32 (default), `lg` 36, `xl` 40 at the comfortable density. */
  size?: ButtonSize;
  shape?: "rounded" | "pill";
  /** `center` groups icon and label in the middle; a full-width button then pins `trailing` to its end. */
  align?: "start" | "center";
  /** Leading icon; sized by the button. */
  icon?: ReactNode;
  /** Trailing content such as a keyboard hint or arrow. */
  trailing?: ReactNode;
  fullWidth?: boolean;
  /**
   * While `disabled`, keep the button focusable: it is marked `aria-disabled` and ignores presses
   * instead. Pass it while an action the button started runs, so focus stays on the button rather
   * than dropping to the page when it turns disabled.
   */
  focusableWhenDisabled?: boolean;
};

/**
 * UI SDK keeps a button busy while its handler's promise runs. The result is dropped so that only
 * `disabled` decides that, as callers expect.
 */
export const pressHandler = (onClick: MouseEventHandler<HTMLButtonElement> | undefined) =>
  onClick && ((event: MouseEvent<HTMLElement>) => void onClick(event as MouseEvent<HTMLButtonElement>));

/** `tonal` and `raised` have no upstream variant, so they recolor the closest one. */
const VARIANTS = {
  primary: { variant: "default", className: "" },
  tonal: {
    variant: "secondary",
    className:
      "border-(--aidex-color-accent-border) bg-(--aidex-color-accent-soft) text-accent-text hover:border-primary hover:bg-[color-mix(in_srgb,var(--aidex-color-accent)_16%,var(--aidex-color-accent-soft))] aria-expanded:bg-(--aidex-color-accent-soft) aria-expanded:text-accent-text",
  },
  raised: {
    variant: "secondary",
    className: "border-(--aidex-color-border-subtle) bg-popover hover:border-input hover:bg-muted aria-expanded:bg-muted",
  },
  outline: { variant: "outline", className: "" },
  ghost: { variant: "ghost", className: "" },
  danger: { variant: "destructive", className: "" },
} as const;

/** Upstream has no 40px size. */
const SIZES = {
  sm: { size: "sm", className: "gap-(--aidex-control-gap-sm) px-(--aidex-control-pad-x-sm) text-(length:--aidex-text-label)" },
  md: { size: "default", className: "gap-(--aidex-control-gap) px-(--aidex-control-pad-x)" },
  lg: { size: "lg", className: "gap-(--aidex-control-gap) px-(--aidex-control-pad-x)" },
  xl: {
    size: "lg",
    className:
      "h-(--aidex-control-xl) gap-(--aidex-control-gap) px-(--aidex-space-4) text-(length:--aidex-text-lg) [&_svg:not([class*='size-'])]:size-(--aidex-icon-lg)",
  },
} as const;

export function Button({
  variant = "outline",
  size = "md",
  shape = "rounded",
  align = "start",
  icon,
  trailing,
  fullWidth = false,
  onClick,
  className,
  children,
  ...props
}: ButtonProps) {
  const centered = align === "center";
  // The label stays centered in the whole button: `trailing` is taken out of the row, and both sides
  // keep room for it.
  const pinned = centered && fullWidth && trailing != null;
  return (
    <BaseButton
      variant={VARIANTS[variant].variant}
      size={SIZES[size].size}
      className={cn(
        "max-w-full min-w-0 shrink cursor-pointer aria-disabled:cursor-not-allowed aria-disabled:opacity-50",
        EASED,
        TOUCH_TARGET,
        VARIANTS[variant].className,
        SIZES[size].className,
        !centered && "justify-start",
        shape === "pill" && "rounded-full",
        fullWidth && "w-full",
        pinned && "px-(--aidex-space-9)",
        className,
      )}
      {...props}
      onClick={pressHandler(onClick)}
    >
      {icon ? <span className="inline-flex shrink-0">{icon}</span> : null}
      <span className={cn("min-w-0 truncate text-left", !centered && "flex-1")}>{children}</span>
      {trailing ? (
        <span className={cn("inline-flex shrink-0", pinned && "absolute right-(--aidex-control-pad-x)")}>{trailing}</span>
      ) : null}
    </BaseButton>
  );
}
