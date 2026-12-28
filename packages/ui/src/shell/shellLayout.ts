/**
 * Sizing for `ShellFrame`: when the sidebar and the side panel dock beside the main region, and how
 * far each can be resized. Pure functions over CSS px, mirroring the shell tokens in
 * ../tokens/tokens.css (media queries and inline styles cannot read custom properties).
 */

export type WidthLimits = { min: number; max: number };

/** `--aidex-sidebar-width` and its range (`--aidex-sidebar-min-width` / `-max-width`). */
export const SIDEBAR_DEFAULT_WIDTH = 256;
export const SIDEBAR_MIN_WIDTH = 208;
export const SIDEBAR_MAX_WIDTH = 480;
export const PANEL_DEFAULT_WIDTH = 420;
export const PANEL_MIN_WIDTH = 320;
export const PANEL_MAX_WIDTH = 720;

/** `--aidex-main-min-width`: the narrowest main region a docked sidebar leaves. */
export const MAIN_MIN_WIDTH = 640;
/** The narrowest main region left between a docked sidebar and a docked panel. */
export const MAIN_MIN_WIDTH_WITH_PANEL = 480;

/** Below these the sidebar and the panel float over the main region whatever their width. */
const SIDEBAR_DOCK_VIEWPORT = 980;
const PANEL_DOCK_VIEWPORT = 1100;

/** Separator key steps: an arrow moves 8px, Shift+arrow 32px. */
const RESIZE_STEP = 8;
const RESIZE_STEP_LARGE = 32;

/** The narrowest viewport at which a sidebar of `width` docks. */
export function sidebarDockViewport(width: number): number {
  return Math.max(SIDEBAR_DOCK_VIEWPORT, width + MAIN_MIN_WIDTH);
}

/** The narrowest viewport at which the panel docks, next to a docked sidebar of `sidebarWidth` (0 without one). */
export function panelDockViewport(sidebarWidth: number): number {
  return Math.max(PANEL_DOCK_VIEWPORT, sidebarWidth + MAIN_MIN_WIDTH_WITH_PANEL + PANEL_MIN_WIDTH);
}

/** How wide a docked sidebar may be made; next to a docked panel, the panel can give way to its minimum. */
export function sidebarLimits(viewport: number, panelDocked = false): WidthLimits {
  const rest = panelDocked ? MAIN_MIN_WIDTH_WITH_PANEL + PANEL_MIN_WIDTH : MAIN_MIN_WIDTH;
  return limits(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH, viewport - rest);
}

/** How wide a docked panel may be made next to a docked sidebar of `sidebarWidth` (0 without one). */
export function panelLimits(viewport: number, sidebarWidth: number): WidthLimits {
  return limits(PANEL_MIN_WIDTH, PANEL_MAX_WIDTH, viewport - sidebarWidth - MAIN_MIN_WIDTH_WITH_PANEL);
}

function limits(min: number, max: number, room: number): WidthLimits {
  return { min, max: Math.max(min, Math.min(max, Math.floor(room))) };
}

export function clampWidth(width: number, { min, max }: WidthLimits): number {
  return Number.isFinite(width) ? Math.min(max, Math.max(min, Math.round(width))) : min;
}

/** The side of a region its separator is on: `end` for the sidebar, `start` for the panel. */
export type ResizeEdge = "start" | "end";

/**
 * The width after a separator key, or null for any other key. The left and right arrows move the
 * separator, so they widen the sidebar and the panel in opposite directions; ArrowUp and ArrowDown
 * widen and narrow, and Home and End go to the limits.
 */
export function resizeStep(
  key: string,
  shift: boolean,
  current: number,
  range: WidthLimits,
  edge: ResizeEdge = "end",
): number | null {
  const step = shift ? RESIZE_STEP_LARGE : RESIZE_STEP;
  const outward = edge === "end" ? "ArrowRight" : "ArrowLeft";
  const inward = edge === "end" ? "ArrowLeft" : "ArrowRight";
  if (key === outward || key === "ArrowUp") return clampWidth(current + step, range);
  if (key === inward || key === "ArrowDown") return clampWidth(current - step, range);
  if (key === "Home") return range.min;
  if (key === "End") return range.max;
  return null;
}
