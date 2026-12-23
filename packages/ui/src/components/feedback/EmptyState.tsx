import type { ComponentPropsWithRef, ReactNode } from "react";
import { cx } from "../../utils/cx";
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "../ui/empty";

export type EmptyStateProps = Omit<ComponentPropsWithRef<"div">, "title" | "children"> & {
  /** Decorative icon above the title. */
  icon?: ReactNode;
  title: ReactNode;
  description?: ReactNode;
  /** Next steps, typically one or two `Button`s. */
  actions?: ReactNode;
  /** Heading level for the title; omit to render a paragraph that leaves the page outline alone. */
  titleLevel?: 2 | 3 | 4;
};

/** Centered placeholder for a page or panel with nothing to show yet. */
export function EmptyState({ icon, title, description, actions, titleLevel, className, ...props }: EmptyStateProps) {
  const Title = titleLevel ? (`h${titleLevel}` as const) : "p";
  return (
    <Empty
      className={cx("mx-auto max-w-[430px] flex-none gap-(--aidex-space-5) px-(--aidex-space-4) py-(--aidex-space-8) wrap-anywhere", className)}
      {...props}
    >
      <EmptyHeader className="max-w-full gap-(--aidex-space-2)">
        {icon ? (
          <EmptyMedia aria-hidden="true" className="text-(--aidex-color-text-secondary) [&_svg]:size-7">
            {icon}
          </EmptyMedia>
        ) : null}
        <EmptyTitle className="tracking-normal">
          <Title className="text-base leading-snug font-semibold text-balance">{title}</Title>
        </EmptyTitle>
        {description ? <EmptyDescription className="text-pretty">{description}</EmptyDescription> : null}
      </EmptyHeader>
      {actions ? <EmptyContent className="max-w-full flex-row flex-wrap justify-center gap-(--aidex-space-3)">{actions}</EmptyContent> : null}
    </Empty>
  );
}
