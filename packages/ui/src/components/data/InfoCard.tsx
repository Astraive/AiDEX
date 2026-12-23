import type { ReactNode } from "react";
import { cx } from "../../utils/cx";
import { Card, CardContent } from "../ui/card";
import { CARD_SURFACE } from "./surface";

export type InfoCardProps = {
  /** Decorative icon shown top-left. */
  icon: ReactNode;
  /** Status shown top-right, typically a `Badge`. */
  status?: ReactNode;
  /** What is being described, e.g. "CPU". */
  label: string;
  /** The headline fact, e.g. the detected model. */
  value: ReactNode;
  /** Supporting detail under the value. */
  detail?: ReactNode;
  className?: string;
};

/** Card summarizing one fact: label, value, and detail, with an icon and status. */
export function InfoCard({ icon, status, label, value, detail, className }: InfoCardProps) {
  // Status follows the facts in DOM order so assistive technology reads "CPU ..." before "Detected";
  // the grid places it top-right visually.
  return (
    <Card className={cx(CARD_SURFACE, "[--card-spacing:var(--aidex-space-4)]", className)}>
      <CardContent className="grid grid-cols-[minmax(0,1fr)_auto] items-start gap-x-(--aidex-space-3) gap-y-(--aidex-space-4) [grid-template-areas:'icon_status'_'body_body']">
        <span className="inline-flex [grid-area:icon] [&_svg]:size-7">{icon}</span>
        <dl className="flex min-w-0 flex-col gap-(--aidex-space-1) wrap-anywhere [grid-area:body]">
          <dt className="text-base leading-snug font-semibold">{label}</dt>
          <dd className="text-base leading-snug">{value}</dd>
          {detail ? <dd className="text-sm text-muted-foreground">{detail}</dd> : null}
        </dl>
        {status ? <span className="inline-flex [grid-area:status]">{status}</span> : null}
      </CardContent>
    </Card>
  );
}
