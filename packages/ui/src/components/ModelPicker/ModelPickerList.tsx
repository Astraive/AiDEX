"use client";

import { cn } from "cn";
import { useRef, type MouseEvent, type Ref } from "react";
import { Badge } from "#components/ui/badge";
import { Kbd } from "#components/ui/kbd";
import { BrandIcon } from "../../icons/brands/BrandIcon";
import { CheckIcon, ChevronRightIcon, StarFilledIcon, StarIcon } from "../../icons/interface";
import { Tooltip } from "../../primitives/Tooltip";
import { useTextCut } from "../overlay/CommandMenu/useTextCut";
import type { ModelPickerModel } from "./types";
import {
  jumpLabel,
  modelBadges,
  modelDetailLine,
  modelDisplayName,
  type LegacyRow,
  type ModelRow,
  type PickerRow,
} from "./view";

const BADGE_COLOR: Record<string, string> = { New: "text-accent-text", Unavailable: "text-warning" };

/** Marks the texts that `useTextCut` measures. */
const NAME = "model-name";
const DETAIL = "model-detail";

const OPTION =
  "flex min-h-(--aidex-control-xl) min-w-0 shrink-0 cursor-pointer items-center gap-2 rounded-md py-1 pr-1 pl-2 text-foreground select-none";
/**
 * Focus stays in the search field, so the row it acts on is tinted as under the pointer, and gets a ring while
 * the keyboard moves it.
 */
const ACTIVE = "bg-muted in-data-[modality=keyboard]:ring-1 in-data-[modality=keyboard]:ring-ring/60 in-data-[modality=keyboard]:ring-inset";

type ModelPickerListProps = {
  id: string;
  rows: readonly PickerRow[];
  /** Row id of the active (highlighted) option. */
  activeId: string | null;
  /**
   * The input that last moved the highlight. The active option shows a ring only after keyboard
   * use; under the pointer it is just tinted, as hover is.
   */
  modality: "keyboard" | "pointer";
  /** DOM id of each row's option element. */
  optionId: (rowId: string) => string;
  value: string | null;
  jumpKeys: readonly string[];
  jumpModifierLabel?: string;
  /** Shown instead of options when there are none; omit to render nothing. */
  emptyText?: string | null;
  /** Favorites view: un-starring removes the row, so keyboard focus moves back to search. */
  favoritesView: boolean;
  onActivate: (rowId: string) => void;
  onSelectModel: (model: ModelPickerModel) => void;
  onToggleLegacy: (providerId: string) => void;
  onToggleFavorite: (key: string, removesRow: boolean) => void;
  listRef?: Ref<HTMLDivElement>;
};

// Options keep focus in the search field (aria-activedescendant), so pointer presses must not move it.
const keepFocus = (event: MouseEvent) => event.preventDefault();

/** The model listbox: model options, the legacy expander, or an empty message. */
export function ModelPickerList({
  id,
  rows,
  activeId,
  modality,
  optionId,
  value,
  jumpKeys,
  jumpModifierLabel,
  emptyText,
  favoritesView,
  onActivate,
  onSelectModel,
  onToggleLegacy,
  onToggleFavorite,
  listRef,
}: ModelPickerListProps) {
  const empty = rows.length === 0;
  // Browsers can replay a mouse move when the list scrolls under a resting pointer; only real
  // pointer movement may take the active option away from the keyboard.
  const pointerRef = useRef<{ x: number; y: number } | null>(null);
  const handleHover = (event: MouseEvent, rowId: string | null) => {
    const last = pointerRef.current;
    if (last && last.x === event.clientX && last.y === event.clientY) return;
    pointerRef.current = { x: event.clientX, y: event.clientY };
    // Disabled rows (null) are skipped like they are for the keyboard.
    if (rowId !== null && rowId !== activeId) onActivate(rowId);
  };
  return (
    <>
      <div
        ref={listRef}
        id={id}
        role="listbox"
        aria-label="Models"
        data-modality={modality}
        className={cn(
          "flex min-h-0 flex-auto scroll-py-1 flex-col gap-0.5 overflow-x-hidden overflow-y-auto overscroll-contain px-1 pt-1 pb-2",
          empty && "flex-none p-0",
        )}
      >
        {rows.map((row) =>
          row.type === "legacy" ? (
            <LegacyOption
              key={row.id}
              row={row}
              domId={optionId(row.id)}
              active={row.id === activeId}
              onHover={handleHover}
              onToggle={onToggleLegacy}
            />
          ) : (
            <ModelOption
              key={row.id}
              row={row}
              domId={optionId(row.id)}
              active={row.id === activeId}
              selected={row.model.key === value}
              jumpIndex={jumpKeys.indexOf(row.model.key)}
              jumpModifierLabel={jumpModifierLabel}
              favoritesView={favoritesView}
              onHover={handleHover}
              onSelect={onSelectModel}
              onToggleFavorite={onToggleFavorite}
            />
          ),
        )}
      </div>
      {empty && emptyText ? <p className="px-3 py-4 text-center text-sm text-muted-foreground">{emptyText}</p> : null}
    </>
  );
}

function ModelOption({
  row,
  domId,
  active,
  selected,
  jumpIndex,
  jumpModifierLabel,
  favoritesView,
  onHover,
  onSelect,
  onToggleFavorite,
}: {
  row: ModelRow;
  domId: string;
  active: boolean;
  selected: boolean;
  jumpIndex: number;
  jumpModifierLabel?: string;
  favoritesView: boolean;
  onHover: (event: MouseEvent, rowId: string | null) => void;
  onSelect: (model: ModelPickerModel) => void;
  onToggleFavorite: (key: string, removesRow: boolean) => void;
}) {
  const { model, provider, favorite, disabled } = row;
  const providerName = provider?.name ?? model.providerId;
  const name = modelDisplayName(model);
  const badges = modelBadges(model);
  const detail = modelDetailLine(model, providerName);
  const jump = jumpIndex >= 0 && jumpModifierLabel ? jumpLabel(jumpModifierLabel, jumpIndex) : null;
  const shortcut =
    jumpIndex >= 0 && jumpModifierLabel ? `${jumpModifierLabel === "⌘" ? "Meta" : "Control"}+${jumpIndex + 1}` : undefined;
  // Beside the row, on hover: why it is unavailable, or what the row does not show in full (the full
  // name, the description, a detail line it cuts off). Nothing when it would only repeat the row.
  const nameCut = useTextCut(domId, [NAME]);
  const detailCut = useTextCut(domId, [DETAIL]);
  const tooltip = disabled
    ? (model.disabledReason ?? undefined)
    : [model.name, model.description, detailCut ? detail : null].filter(Boolean).join(" — ");
  const showTooltip =
    Boolean(tooltip) && (disabled || Boolean(model.description) || model.name !== name || nameCut || detailCut);

  return (
    <Tooltip
      content={tooltip}
      disabled={!showTooltip}
      side="right"
      sideOffset={8}
      // The row itself holds the name, the detail and the reason.
      describe={false}
    >
      <div
        id={domId}
        role="option"
        aria-selected={selected}
        aria-disabled={disabled || undefined}
        aria-keyshortcuts={shortcut}
        className={cn(OPTION, selected && "bg-foreground/5", active && ACTIVE, active && selected && "bg-secondary", disabled && "cursor-not-allowed opacity-55")}
        onMouseDown={keepFocus}
        onMouseMove={(event) => {
          onHover(event, disabled ? null : row.id);
        }}
        onClick={() => {
          if (!disabled) onSelect(model);
        }}
      >
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="flex min-w-0 items-center gap-1.5">
            <span className={cn(NAME, "min-w-0 truncate text-(length:--aidex-text-label) leading-4 font-medium")}>{name}</span>
            {badges.map((badge) => (
              <Badge key={badge} variant="outline" className={cn("h-4 px-1.5 text-(length:--aidex-text-2xs) text-muted-foreground", BADGE_COLOR[badge])}>
                {badge}
              </Badge>
            ))}
          </span>
          <span className="flex min-w-0 items-center gap-1.5 text-muted-foreground">
            {provider ? (
              <BrandIcon
                brand={provider.brand}
                monogramLabel={provider.name}
                size={12}
                className="shrink-0"
                aria-hidden
              />
            ) : null}
            <span className={cn(DETAIL, "min-w-0 truncate text-xs leading-4")}>{detail}</span>
          </span>
        </span>
        <span className="inline-flex shrink-0 items-center gap-1">
          {selected ? <CheckIcon className="size-4 text-accent-text" /> : null}
          {jump ? (
            <Kbd aria-hidden="true" className="text-(length:--aidex-text-2xs)">
              {jump}
            </Kbd>
          ) : null}
          {favorite ? <span className="sr-only">Favorite</span> : null}
          {disabled && model.disabledReason ? <span className="sr-only">Not available: {model.disabledReason}</span> : null}
          {/* For the pointer only: an option cannot hold a control. The keyboard has a button below the list. */}
          <Tooltip content={favorite ? "Remove from favorites" : "Add to favorites"} describe={false} disabled={disabled}>
            <span
              aria-hidden="true"
              data-slot="favorite"
              className={cn(
                "grid size-(--aidex-control-sm) place-items-center rounded-md text-muted-foreground [&_svg]:size-4",
                !disabled && "hover:bg-foreground/10 hover:text-foreground",
                // Filled as well as colored, so the state is not told by color alone.
                favorite && "text-warning hover:text-warning",
              )}
              onMouseDown={keepFocus}
              onClick={(event) => {
                event.stopPropagation();
                if (!disabled) onToggleFavorite(model.key, favoritesView && favorite);
              }}
            >
              {favorite ? <StarFilledIcon /> : <StarIcon />}
            </span>
          </Tooltip>
        </span>
      </div>
    </Tooltip>
  );
}

function LegacyOption({
  row,
  domId,
  active,
  onHover,
  onToggle,
}: {
  row: LegacyRow;
  domId: string;
  active: boolean;
  onHover: (event: MouseEvent, rowId: string | null) => void;
  onToggle: (providerId: string) => void;
}) {
  const count = `${row.count} ${row.count === 1 ? "model" : "models"}`;
  return (
    <div
      id={domId}
      role="option"
      aria-selected={false}
      className={cn(OPTION, active && ACTIVE)}
      onMouseDown={keepFocus}
      onMouseMove={(event) => {
        onHover(event, row.id);
      }}
      onClick={() => onToggle(row.providerId)}
    >
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="text-(length:--aidex-text-label) leading-4 font-medium">Legacy models</span>
        <span className="text-xs leading-4 text-muted-foreground">{count}</span>
      </span>
      <span className="sr-only">{row.expanded ? "Expanded" : "Collapsed"}</span>
      <ChevronRightIcon className={cn("mr-1 size-4 shrink-0 text-muted-foreground transition-transform motion-reduce:transition-none", row.expanded && "rotate-90")} />
    </div>
  );
}
