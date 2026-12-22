import type { ComponentPropsWithRef, MouseEvent, ReactNode } from "react";
import { CheckCircleIcon } from "../../icons/actions";
import { Card, CardContent, CardDescription, CardFooter, CardHeader, CardTitle } from "../ui/card";
import { cx } from "../../utils/cx";
import { CARD_SURFACE } from "./surface";

export type EntityCardProps = Omit<ComponentPropsWithRef<"div">, "title" | "onSelect" | "children"> & {
  /** Leading visual, typically an `IconBadge` or `Avatar`. */
  media?: ReactNode;
  title: ReactNode;
  subtitle?: ReactNode;
  /** Status or category pills, typically `Badge`s. */
  badges?: ReactNode;
  description?: ReactNode;
  /** Actions such as `Button`s; they stay clickable above the card's own target. */
  footer?: ReactNode;
  /** Marks the card as the current choice with the accent border and a check. */
  selected?: boolean;
  /** Makes the whole card a target through its title button. */
  onSelect?: (event: MouseEvent<HTMLButtonElement>) => void;
  titleLevel?: 2 | 3 | 4;
};

/** Catalog card for agents, models, or plugins: media, title, badges, description, and actions. */
export function EntityCard({
  media,
  title,
  subtitle,
  badges,
  description,
  footer,
  selected = false,
  onSelect,
  titleLevel = 3,
  className,
  ...props
}: EntityCardProps) {
  const Title = `h${titleLevel}` as const;
  return (
    <Card
      aria-current={selected && !onSelect ? "true" : undefined}
      className={cx(
        CARD_SURFACE,
        "relative h-full gap-(--aidex-space-3)",
        onSelect && "transition-colors hover:border-(--aidex-color-border-strong) hover:bg-(--aidex-color-surface-raised)",
        selected && "border-primary hover:border-primary",
        className,
      )}
      {...props}
    >
      {/* Not a size container: some engines would then end the title's stretched target at the header. */}
      <CardHeader className="flex min-w-0 items-start gap-(--aidex-space-3) [container-type:normal]">
        {media ? <span className="inline-flex shrink-0 text-(--aidex-color-text-secondary)">{media}</span> : null}
        <div className="flex min-w-0 flex-1 flex-col gap-(--aidex-space-1)">
          <CardTitle className="wrap-anywhere">
            <Title className="text-sm leading-snug font-semibold">
              {onSelect ? (
                // Stretched target: the button's ::after covers the card, so the whole card is clickable
                // while the accessible control stays a single, well-named button.
                <button
                  type="button"
                  aria-current={selected ? "true" : undefined}
                  className="cursor-pointer text-left wrap-anywhere after:absolute after:inset-0"
                  onClick={onSelect}
                >
                  {title}
                </button>
              ) : (
                title
              )}
            </Title>
          </CardTitle>
          {subtitle ? <CardDescription className="text-xs wrap-anywhere">{subtitle}</CardDescription> : null}
        </div>
        {selected ? <CheckCircleIcon size={20} className="shrink-0 text-accent-text" /> : null}
      </CardHeader>
      {badges ? <CardContent className="flex flex-wrap gap-(--aidex-space-2)">{badges}</CardContent> : null}
      {description ? (
        <CardContent>
          <p className="line-clamp-3 text-sm wrap-anywhere text-(--aidex-color-text-secondary)">{description}</p>
        </CardContent>
      ) : null}
      {footer ? (
        // Footer actions sit above the stretched title target so they keep their own clicks.
        <CardFooter className="relative z-1 mt-auto flex-wrap gap-(--aidex-space-2) border-0 bg-transparent py-0">
          {footer}
        </CardFooter>
      ) : null}
    </Card>
  );
}
