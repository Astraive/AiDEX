import type { ReactNode } from "react";
import { cx } from "../../utils/cx";
import { Item, ItemActions, ItemContent, ItemMedia } from "../ui/item";

export type MediaItemProps = {
  /** Leading visual, typically an `IconBadge` or icon. */
  media?: ReactNode;
  title: ReactNode;
  description?: ReactNode;
  /** Trailing content such as a `StatusIndicator`. */
  trailing?: ReactNode;
  /** Heading level for the title; omit when the title is not a section heading. */
  titleLevel?: 1 | 2 | 3;
  /** `lg` enlarges the text for standalone summaries. */
  size?: "md" | "lg";
  className?: string;
};

/** Media object: a leading visual beside a title and description, with optional trailing status. */
export function MediaItem({ media, title, description, trailing, titleLevel, size = "md", className }: MediaItemProps) {
  const Title = titleLevel ? (`h${titleLevel}` as const) : "p";
  return (
    <Item className={cx("min-w-0 gap-(--aidex-space-4) rounded-none border-0 p-0", className)}>
      {media ? <ItemMedia className="translate-y-0! self-center!">{media}</ItemMedia> : null}
      <ItemContent className="min-w-0 flex-[1_1_10rem] gap-(--aidex-space-1)">
        <Title className={cx("leading-snug font-semibold wrap-anywhere", size === "lg" ? "text-xl" : "text-base")}>{title}</Title>
        {description ? <p className="text-sm leading-normal wrap-anywhere text-(--aidex-color-text-secondary)">{description}</p> : null}
      </ItemContent>
      {trailing ? <ItemActions>{trailing}</ItemActions> : null}
    </Item>
  );
}
