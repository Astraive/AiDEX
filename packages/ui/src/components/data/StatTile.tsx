import type { ComponentPropsWithRef, ReactNode } from "react";
import { CheckCircleIcon } from "../../icons/actions";
import { AlertTriangleIcon, XCircleIcon } from "../../icons/interface";
import { cx } from "../../utils/cx";
import { Card, CardContent } from "../ui/card";
import { CARD_SURFACE } from "./surface";

export type StatTileTone = "default" | "accent" | "success" | "warning" | "danger";

export type StatTileProps = Omit<ComponentPropsWithRef<"div">, "children"> & {
  /** What is measured, in sentence case, e.g. "Tokens per second". */
  label: ReactNode;
  /** The pre-formatted figure, e.g. "42.1" or "12.9K". */
  value: ReactNode;
  /** Context under the value, e.g. "Last 24 hours". */
  hint?: ReactNode;
  /** Decorative icon shown in a tinted chip. */
  icon?: ReactNode;
  /** An accent for the icon chip. It claims nothing by itself: say the status in `value`, `hint` or `statusLabel`. */
  tone?: StatTileTone;
  /** The status in a word, for a status tone: adds that tone's shape beside the label, named by this word. */
  statusLabel?: string;
};

const STATUS = {
  success: { Icon: CheckCircleIcon, className: "text-success" },
  warning: { Icon: AlertTriangleIcon, className: "text-warning" },
  danger: { Icon: XCircleIcon, className: "text-destructive" },
} as const;

const CHIP: Record<StatTileTone, string> = {
  default: "bg-muted text-(--aidex-color-text-secondary)",
  accent: "bg-(--aidex-color-accent-soft) text-accent-text",
  success: "bg-success/14 text-success",
  warning: "bg-warning/14 text-warning",
  danger: "bg-destructive/14 text-destructive",
};

/** Dashboard metric tile: a label, a headline value, and an optional hint. */
export function StatTile({ label, value, hint, icon, tone = "default", statusLabel, className, ...props }: StatTileProps) {
  const status =
    statusLabel && (tone === "success" || tone === "warning" || tone === "danger") ? STATUS[tone] : null;
  return (
    <Card className={cx(CARD_SURFACE, className)} {...props}>
      <CardContent className="flex items-start justify-between gap-(--aidex-space-4)">
        <dl className="flex min-w-0 flex-1 flex-col gap-(--aidex-space-1) wrap-anywhere">
          <dt className="flex items-center gap-(--aidex-space-2) text-sm font-medium text-(--aidex-color-text-secondary)">
            {status ? (
              <status.Icon
                size={14}
                role="img"
                aria-label={statusLabel}
                aria-hidden={undefined}
                className={cx("shrink-0", status.className)}
              />
            ) : null}
            <span className="min-w-0">{label}</span>
          </dt>
          <dd className="text-[calc(var(--aidex-text-xl)+var(--aidex-space-0-5))] leading-tight font-semibold tracking-tight">
            {value}
          </dd>
          {hint ? <dd className="text-xs text-muted-foreground">{hint}</dd> : null}
        </dl>
        {icon ? (
          <span
            aria-hidden="true"
            className={cx(
              "grid size-(--aidex-control-sm) shrink-0 place-items-center rounded-(--aidex-radius-sm) [&_svg]:size-4",
              CHIP[tone],
            )}
          >
            {icon}
          </span>
        ) : null}
      </CardContent>
    </Card>
  );
}
