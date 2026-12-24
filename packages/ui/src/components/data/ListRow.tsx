import type { ComponentPropsWithRef, MouseEvent, ReactNode } from "react";
import { ChevronRightIcon } from "../../icons/interface";
import { cx } from "../../utils/cx";
import { Item } from "../ui/item";
import { ROW_HOVER, ROW_ITEM } from "./surface";

export type ListRowProps = Omit<ComponentPropsWithRef<"li">, "title" | "onSelect" | "children"> & {
  /** Leading visual, typically an icon or `IconBadge`. */
  media?: ReactNode;
  title: ReactNode;
  subtitle?: ReactNode;
  /** Secondary facts shown as aligned muted columns; they wrap under the title in narrow lists. */
  meta?: readonly ReactNode[];
  /** Independent controls such as a `Button`; they stay outside the row's own click target. */
  trailing?: ReactNode;
  /** Marks the row as the current item. */
  selected?: boolean;
  /** Turns the row's main area into a button that fills the row. */
  onSelect?: (event: MouseEvent<HTMLButtonElement>) => void;
};

/** One row of a `List`: media, title and subtitle, meta columns, and trailing controls. */
export function ListRow({
  media,
  title,
  subtitle,
  meta,
  trailing,
  selected = false,
  onSelect,
  className,
  ...props
}: ListRowProps) {
  // Spans only, since the row's content may sit inside a button.
  const content = (
    <>
      {media ? <span className="inline-flex shrink-0 text-(--aidex-color-text-secondary)">{media}</span> : null}
      {/* The title column keeps at least 10rem; past that the meta columns give way first. */}
      <span className="grid min-w-0 flex-1 grid-cols-[minmax(min(10rem,100%),1fr)_minmax(0,auto)] items-center gap-x-(--aidex-space-4) @max-[760px]:grid-cols-[minmax(0,1fr)]">
        <span className="col-start-1 text-sm leading-snug font-medium wrap-break-word">{title}</span>
        {subtitle ? (
          <span className="col-start-1 mt-(--aidex-space-1) text-xs text-muted-foreground wrap-break-word">{subtitle}</span>
        ) : null}
        {meta?.length ? (
          <span className="col-start-2 row-span-2 row-start-1 flex min-w-0 gap-(--aidex-space-3) text-xs text-muted-foreground select-none @max-[760px]:col-start-1 @max-[760px]:row-span-1 @max-[760px]:row-start-auto @max-[760px]:mt-(--aidex-space-1) @max-[760px]:flex-wrap @max-[760px]:gap-y-0">
            {meta.map((item, index) => (
              // Meta entries are positional columns, so the index is their identity.
              <span key={index} className="w-(--list-meta-width,120px) min-w-0 wrap-anywhere @max-[760px]:w-auto">
                {item}
              </span>
            ))}
          </span>
        ) : null}
      </span>
    </>
  );

  return (
    <li
      aria-current={selected && !onSelect ? "true" : undefined}
      className={cx(
        "flex min-w-0 items-center gap-(--aidex-space-3) border-b border-border",
        onSelect && ROW_HOVER,
        // The inset bar is a non-color cue for the current row, alongside the tint.
        selected && "bg-(--aidex-color-accent-soft) shadow-[inset_2px_0_0_var(--aidex-color-accent)] hover:bg-(--aidex-color-accent-soft)",
        className,
      )}
      {...props}
    >
      {onSelect ? (
        <Item
          render={<button type="button" aria-current={selected ? "true" : undefined} onClick={onSelect} />}
          className={cx(ROW_ITEM, "cursor-pointer")}
        >
          {content}
          <ChevronRightIcon size={16} className="shrink-0 text-muted-foreground" />
        </Item>
      ) : (
        <Item className={ROW_ITEM}>{content}</Item>
      )}
      {trailing ? (
        <span className="inline-flex shrink-0 items-center gap-(--aidex-space-2) pr-(--aidex-space-2) [&_:focus-visible]:-outline-offset-2">
          {trailing}
        </span>
      ) : null}
    </li>
  );
}
