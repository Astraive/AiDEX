import { useId, type ComponentPropsWithRef, type ReactNode } from "react";
import { AlertTriangleIcon } from "../../icons/interface";
import { cx } from "../../utils/cx";
import { CARD_SURFACE, FOCUS_OUTLINE } from "../data/surface";
import { Button } from "../ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "../ui/card";
import { SettingRow } from "./SettingRow";

export type DangerZoneProps = Omit<ComponentPropsWithRef<"section">, "title"> & {
  title?: ReactNode;
  description?: ReactNode;
  /** Heading level of the title (default 3). */
  titleLevel?: 2 | 3 | 4;
  /** Usually `DangerAction` rows. */
  children: ReactNode;
};

/** The group for actions that delete or cannot be undone, set apart by a border, an icon, and its title. */
export function DangerZone({ title = "Danger zone", description, titleLevel = 3, className, children, ...props }: DangerZoneProps) {
  const titleId = useId();
  const Title = `h${titleLevel}` as const;
  return (
    <section aria-labelledby={titleId} className={cx("min-w-0", className)} {...props}>
      <Card className={cx(CARD_SURFACE, "gap-(--aidex-space-2) border-destructive/45 [--card-spacing:var(--aidex-space-4)] py-(--aidex-space-3) has-data-[slot=card-footer]:pb-(--aidex-space-3)")}>
        <CardHeader className="flex min-w-0 flex-col gap-(--aidex-space-2)">
          <CardTitle className="flex min-w-0 items-center gap-(--aidex-space-2) text-destructive">
            <AlertTriangleIcon size={16} className="shrink-0" />
            <Title id={titleId} className="min-w-0 text-sm leading-snug font-semibold wrap-anywhere">
              {title}
            </Title>
          </CardTitle>
          {description ? (
            <CardDescription className="text-(length:--aidex-text-label) wrap-anywhere">{description}</CardDescription>
          ) : null}
        </CardHeader>
        <CardContent className="min-w-0 [&>:last-child]:border-b-0">{children}</CardContent>
      </Card>
    </section>
  );
}

export type DangerActionProps = {
  title: ReactNode;
  /** What is lost, and whether it can be undone. */
  description: ReactNode;
  /** The button's text, naming the action, e.g. "Delete project". */
  actionLabel: string;
  /** Ask for confirmation before doing anything that cannot be undone. */
  onAction: () => void;
  disabled?: boolean;
};

/** One dangerous action inside a `DangerZone`: what it does, and the button that starts it. */
export function DangerAction({ title, description, actionLabel, onAction, disabled }: DangerActionProps) {
  return (
    <SettingRow
      title={title}
      description={description}
      control={
        <Button
          variant="destructive"
          className={`${FOCUS_OUTLINE} focus-visible:outline-offset-2`}
          disabled={disabled}
          onClick={onAction}
        >
          {actionLabel}
        </Button>
      }
    />
  );
}
