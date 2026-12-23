/** The AiDEX look of a vendored `Card`: a subtle border, no ring, and padding that follows the density. */
export const CARD_SURFACE =
  "min-w-0 overflow-visible rounded-(--aidex-radius-lg) border border-(--aidex-color-border-subtle) ring-0 [--card-spacing:var(--aidex-space-3)] has-data-[slot=card-footer]:pb-(--card-spacing)";

/**
 * The package's solid focus outline, for a vendored control that would swap it for a faint ring: the
 * ring is hard to see, and forced colors drop it altogether. Add an outline offset beside it.
 */
export const FOCUS_OUTLINE =
  "focus-visible:ring-0 focus-visible:outline-2 focus-visible:outline-solid focus-visible:outline-(--aidex-color-focus)";

/** A row of a ruled list on the vendored `Item`: square, edge to edge, its focus outline kept inside. */
export const ROW_ITEM = `min-h-(--aidex-row-lg) min-w-0 flex-1 flex-nowrap gap-(--aidex-space-3) rounded-none border-0 px-(--aidex-space-2) py-(--aidex-space-1-5) text-left ${FOCUS_OUTLINE} focus-visible:-outline-offset-2`;

/** Hover tint of rows: light enough that every text color stays readable on it. */
export const ROW_HOVER = "transition-colors hover:bg-foreground/3";
