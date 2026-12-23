import type { ComponentPropsWithRef } from "react";
import { CheckCircleIcon } from "../../icons/actions";
import { AlertTriangleIcon, InfoIcon, XCircleIcon } from "../../icons/interface";
import { cx } from "../../utils/cx";
import { Alert, AlertDescription } from "../ui/alert";

export type NoticeProps = ComponentPropsWithRef<"div"> & {
  tone?: "info" | "success" | "warning" | "danger";
  /** `plain` is an inline note with an icon; `banner` adds a tinted, bordered box for outcomes. */
  variant?: "plain" | "banner";
};

// Each tone has its own shape, and every tone but info names itself to screen readers.
const TONES = {
  info: { Icon: InfoIcon, name: undefined, icon: "*:[svg]:text-muted-foreground", text: "text-(--aidex-color-text-secondary)", banner: "border-border bg-(--aidex-color-surface-raised)" },
  success: { Icon: CheckCircleIcon, name: "Success", icon: "*:[svg]:text-accent-text", text: "text-(--aidex-color-text-secondary)", banner: "border-(--aidex-color-accent-subtle-border) bg-(--aidex-color-accent-soft) text-foreground" },
  warning: { Icon: AlertTriangleIcon, name: "Warning", icon: "*:[svg]:text-warning", text: "text-(--aidex-color-text-secondary)", banner: "border-warning/40 bg-warning/8 text-foreground" },
  danger: { Icon: XCircleIcon, name: "Error", icon: "*:[svg]:text-destructive", text: "text-destructive", banner: "border-destructive/45 bg-destructive/8" },
} as const;

/** Short contextual message with a tone icon. Pass `role="alert"` for errors that appear after an action. */
export function Notice({ tone = "info", variant = "plain", role, className, children, ...props }: NoticeProps) {
  const { Icon, name, icon, text, banner } = TONES[tone];
  return (
    <Alert
      // The vendored alert always announces itself; a notice that was there all along must not.
      role={role}
      data-tone={tone}
      className={cx(
        "min-w-0 text-(length:--aidex-text-label) leading-relaxed wrap-anywhere has-[>svg]:grid-cols-[auto_minmax(0,1fr)] has-[>svg]:gap-x-(--aidex-space-3)",
        "bg-transparent *:[svg]:translate-y-[calc((1.625em-var(--aidex-icon-md))/2)]",
        icon,
        text,
        variant === "banner" ? cx("rounded-(--aidex-radius-md) px-(--aidex-space-3-5) py-(--aidex-space-3)", banner) : "border-0 p-0",
        className,
      )}
      {...props}
    >
      <Icon size={16} {...(name ? { role: "img", "aria-label": name, "aria-hidden": undefined } : {})} />
      <AlertDescription className="min-w-0 text-(length:--aidex-text-label) leading-relaxed text-inherit text-pretty">
        {children}
      </AlertDescription>
    </Alert>
  );
}
