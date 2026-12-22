/** The AiDEX look of a vendored `Card`: a subtle border, no ring, and padding that follows the density. */
export const CARD_SURFACE =
  "min-w-0 overflow-visible rounded-(--aidex-radius-lg) border border-(--aidex-color-border-subtle) ring-0 [--card-spacing:var(--aidex-space-3)]";

/** A row of a ruled list on the vendored `Item`: square, edge to edge, its focus ring kept inside. */
export const ROW_ITEM =
  "min-h-(--aidex-row-lg) min-w-0 flex-1 flex-nowrap gap-(--aidex-space-3) rounded-none border-0 px-(--aidex-space-2) py-(--aidex-space-1-5) text-left focus-visible:ring-inset";

/** Hover tint of rows: light enough that every text color stays readable on it. */
export const ROW_HOVER = "transition-colors hover:bg-foreground/3";
