import { useId, type ComponentPropsWithRef, type ReactNode } from "react";
import { BrandIcon } from "../../icons/brands/BrandIcon";
import { CheckCircleIcon } from "../../icons/actions";
import { cx } from "../../utils/cx";
import { Item } from "../ui/item";
import { FOCUS_OUTLINE } from "./surface";

export type ProviderTileProps = Omit<ComponentPropsWithRef<"button">, "onSelect" | "children" | "type"> & {
  /** Brand glyph key; unknown keys show a monogram of `name`. */
  brand: string;
  name: string;
  /** Supporting text, up to two lines; longer text is cut and kept in the tooltip. */
  description?: string;
  /** Small `Badge`s such as "API key" or "Local". */
  badges?: ReactNode;
  /**
   * Marks the tile as the current choice (`aria-pressed`). Leave undefined when the tile is a plain
   * action that opens the next step.
   */
  selected?: boolean;
  onSelect: () => void;
  disabled?: boolean;
};

/** Compact catalog card for choosing a provider or runtime to add. */
export function ProviderTile({
  brand,
  name,
  description,
  badges,
  selected,
  onSelect,
  disabled = false,
  className,
  title,
  ...props
}: ProviderTileProps) {
  const descriptionId = useId();
  return (
    <Item
      variant="outline"
      render={
        <button
          type="button"
          aria-pressed={selected}
          aria-describedby={description ? descriptionId : undefined}
          title={title ?? description}
          disabled={disabled}
          onClick={onSelect}
          {...props}
        />
      }
      className={cx(
        "h-full min-h-[calc(2*var(--aidex-control-md))] min-w-0 cursor-pointer flex-col flex-nowrap items-stretch gap-(--aidex-space-2) border-(--aidex-color-border-subtle) bg-card p-(--aidex-space-3) text-left",
        "enabled:hover:border-(--aidex-color-border-strong) enabled:hover:bg-(--aidex-color-surface-raised)",
        `${FOCUS_OUTLINE} focus-visible:outline-offset-2`,
        "disabled:cursor-not-allowed disabled:border-dashed disabled:text-muted-foreground disabled:grayscale",
        // Accent border plus a heavier inset edge and a check, so the choice does not rely on color alone.
        selected &&
          "border-primary bg-(--aidex-color-accent-soft) shadow-[inset_0_0_0_1px_var(--aidex-color-accent)] enabled:hover:border-primary enabled:hover:bg-(--aidex-color-accent-soft)",
        className,
      )}
    >
      <span className="flex min-w-0 items-center gap-(--aidex-space-3)">
        <span className="grid size-7 shrink-0 place-items-center">
          <BrandIcon brand={brand} monogramLabel={name} size={28} aria-hidden />
        </span>
        <span className="min-w-0 flex-1 text-sm leading-snug font-semibold wrap-break-word">{name}</span>
        {selected ? <CheckCircleIcon size={16} className="shrink-0 text-accent-text" /> : null}
      </span>
      {description ? (
        <span id={descriptionId} className="line-clamp-2 min-w-0 text-xs wrap-anywhere text-muted-foreground">
          {description}
        </span>
      ) : null}
      {badges ? <span className="mt-auto flex flex-wrap gap-(--aidex-space-1)">{badges}</span> : null}
    </Item>
  );
}
