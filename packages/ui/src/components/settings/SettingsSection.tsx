import { useId, type ComponentPropsWithRef, type ReactNode } from "react";
import { cx } from "../../utils/cx";
import { CARD_SURFACE } from "../data/surface";
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from "../ui/card";

export type SettingsSectionProps = Omit<ComponentPropsWithRef<"section">, "title" | "children"> & {
  title: ReactNode;
  /** Leading icon in the header, e.g. a stroke icon or `BrandIcon`. */
  icon?: ReactNode;
  description?: ReactNode;
  /** Header controls such as `Button`s, aligned to the end of the title row. */
  actions?: ReactNode;
  /** Heading level of the title (default 3). */
  titleLevel?: 2 | 3 | 4;
  children?: ReactNode;
};

/** Bordered, titled settings group: a header row (icon, title, actions), optional description, and a body column. */
export function SettingsSection({
  title,
  icon,
  description,
  actions,
  titleLevel = 3,
  className,
  children,
  ...props
}: SettingsSectionProps) {
  const titleId = useId();
  const Title = `h${titleLevel}` as const;
  return (
    <section aria-labelledby={titleId} className={cx("min-w-0", className)} {...props}>
      <Card className={cx(CARD_SURFACE, "gap-(--aidex-space-3) [--card-spacing:var(--aidex-space-4)] py-(--aidex-space-3) has-data-[slot=card-footer]:pb-(--aidex-space-3)")}>
        <CardHeader className="flex min-w-0 flex-col gap-(--aidex-space-2)">
          <div className="flex w-full min-w-0 flex-wrap items-center justify-between gap-(--aidex-space-3)">
            <CardTitle className="flex min-w-0 flex-auto items-center gap-(--aidex-space-2)">
              {icon ? (
                <span className="inline-flex shrink-0 text-(--aidex-color-text-secondary) [&_svg]:size-4" aria-hidden="true">
                  {icon}
                </span>
              ) : null}
              <Title id={titleId} className="min-w-0 text-sm leading-snug font-semibold wrap-anywhere">
                {title}
              </Title>
            </CardTitle>
            {actions ? <CardAction className="flex flex-wrap items-center gap-(--aidex-space-2) self-center">{actions}</CardAction> : null}
          </div>
          {description ? (
            <CardDescription className="text-(length:--aidex-text-label) wrap-anywhere">{description}</CardDescription>
          ) : null}
        </CardHeader>
        {children != null && children !== false ? (
          <CardContent className="flex min-w-0 flex-col gap-(--aidex-space-3)">{children}</CardContent>
        ) : null}
      </Card>
    </section>
  );
}
