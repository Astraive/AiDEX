"use client";

import { useId, useRef, type CSSProperties, type ReactNode, type Ref, type RefObject } from "react";
import { LAYER_ATTRIBUTE } from "../primitives/openLayers";
import { TooltipProvider } from "../primitives/Tooltip";
import { cx } from "../utils/cx";
import { ResizeSeparator } from "./ResizeSeparator";
import styles from "./ShellFrame.module.css";
import {
  clampWidth,
  PANEL_DEFAULT_WIDTH,
  panelLimits,
  SIDEBAR_DEFAULT_WIDTH,
  sidebarLimits,
} from "./shellLayout";
import { useFloatingRegion, useReturnFocus } from "./useFloatingRegion";
import { useResizeSeparator, useViewportWidth } from "./useResizeSeparator";

/** `docked` places a region beside main; `floating` lays it over main, for windows too narrow to dock. */
export type ShellRegionMode = "docked" | "floating";

export type ShellRegion = {
  content: ReactNode;
  mode?: ShellRegionMode;
  open?: boolean;
  /** Called with `false` when a floating region asks to close (Escape or a press beside it). */
  onOpenChange?: (open: boolean) => void;
  /** The saved width in CSS px. */
  width?: number;
  /**
   * The width once a drag or key press ends: save it and pass it back as `width`. With it, a docked
   * region gets a separator (drag, arrow keys, Home, End, and a double-click for the default width).
   */
  onResizeEnd?: (width: number) => void;
  onResetWidth?: () => void;
  /** The control that opens the region; it gets the focus back when the region closes. */
  toggleRef?: RefObject<HTMLElement | null>;
};

export type ShellFrameProps = {
  /** Usually a `ShellSidebar`. Closed, it stays mounted, hidden and inert. */
  sidebar: ShellRegion;
  /** Usually a `SidePanel`. Closed, it is not rendered. `expanded` gives it the whole main region. */
  panel?: ShellRegion & { expanded?: boolean };
  /** Top of the main region, usually a `ShellHeader`. */
  header?: ReactNode;
  /** The scrolling `<main>`. */
  contentRef?: Ref<HTMLElement>;
  children: ReactNode;
};

const noop = () => undefined;

/**
 * The desktop frame: one sidebar, the main region, and an optional panel on the right. The main
 * region and the panel body are `aidex-main` size containers, so pages fit either. A floating region
 * lies over a scrim, makes what is under it inert, takes focus, and closes on Escape or on a press
 * beside it.
 */
export function ShellFrame({ sidebar, panel, header, contentRef, children }: ShellFrameProps) {
  const sidebarId = useId();
  const panelId = useId();
  const sidebarRef = useRef<HTMLDivElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const viewport = useViewportWidth();

  const sidebarOpen = sidebar.open ?? true;
  const sidebarDocked = sidebar.mode !== "floating";
  const sidebarFloats = !sidebarDocked && sidebarOpen;
  const panelOpen = panel !== undefined && (panel.open ?? true);
  const panelDocked = panel?.mode !== "floating";
  const expanded = panelOpen && panel.expanded === true;
  const panelFloats = panelOpen && !panelDocked && !expanded;

  const savedSidebarWidth = sidebar.width ?? SIDEBAR_DEFAULT_WIDTH;
  const sidebarRoom = sidebarLimits(viewport, panelOpen && panelDocked);
  // A sidebar kept docked in a window too narrow for its width may keep it.
  const sidebarRange = { ...sidebarRoom, max: Math.max(sidebarRoom.max, clampWidth(savedSidebarWidth, sidebarLimits(Infinity))) };
  const sidebarResize = useResizeSeparator({
    width: savedSidebarWidth,
    limits: sidebarRange,
    edge: "end",
    onResizeEnd: sidebar.onResizeEnd,
    onReset: sidebar.onResetWidth,
  });
  const panelRange = panelLimits(viewport, sidebarDocked && sidebarOpen ? sidebarResize.width : 0);
  const panelResize = useResizeSeparator({
    width: clampWidth(panel?.width ?? PANEL_DEFAULT_WIDTH, panelDocked ? panelRange : panelLimits(Infinity, 0)),
    limits: panelRange,
    edge: "start",
    onResizeEnd: panel?.onResizeEnd,
    onReset: panel?.onResetWidth,
  });

  useFloatingRegion(sidebarRef, sidebarFloats, () => sidebar.onOpenChange?.(false));
  useFloatingRegion(panelRef, panelFloats, () => panel?.onOpenChange?.(false));
  useReturnFocus(sidebarRef, sidebarOpen, sidebar.toggleRef);
  useReturnFocus(panelRef, panelOpen, panel?.toggleRef);

  const sidebarStyle = { "--aidex-sidebar-width": `${sidebarResize.width}px` } as CSSProperties;
  const workspaceStyle = panelOpen ? ({ "--_panel-width": `${panelResize.width}px` } as CSSProperties) : undefined;

  return (
    <TooltipProvider>
      <div
        className={cx(
          styles.frame,
          sidebarDocked ? styles.sidebarDocked : styles.sidebarFloating,
          (sidebarResize.resizing || panelResize.resizing) && styles.resizing,
        )}
        data-sidebar={sidebarOpen ? "open" : "closed"}
      >
        <div
          ref={sidebarRef}
          id={sidebarId}
          className={styles.sidebar}
          style={sidebarStyle}
          inert={!sidebarOpen || undefined}
          {...layerAttributes(sidebarFloats)}
        >
          {sidebar.content}
        </div>
        {sidebarDocked ? null : <Scrim open={sidebarFloats} onClose={sidebar.onOpenChange} />}
        <div
          className={cx(styles.workspace, panelOpen && (panelDocked ? styles.panelDocked : styles.panelFloating))}
          data-expanded={expanded ? "" : undefined}
          style={workspaceStyle}
          inert={sidebarFloats || undefined}
        >
          {sidebarDocked && sidebarOpen && sidebar.onResizeEnd ? (
            <ResizeSeparator
              label="Resize sidebar"
              controls={sidebarId}
              value={sidebarResize.width}
              limits={sidebarRange}
              active={sidebarResize.resizing}
              {...sidebarResize.separatorProps}
            />
          ) : null}
          <div className={styles.main} inert={panelFloats || expanded || undefined}>
            {header}
            <main ref={contentRef} className={styles.content}>
              {children}
            </main>
          </div>
          {panel && !panelDocked ? <Scrim open={panelFloats} onClose={panel.onOpenChange} /> : null}
          {panelOpen ? (
            <div ref={panelRef} id={panelId} className={styles.panel} {...layerAttributes(panelFloats)}>
              {panelDocked && !expanded && panel.onResizeEnd ? (
                <ResizeSeparator
                  label="Resize panel"
                  controls={panelId}
                  value={panelResize.width}
                  limits={panelRange}
                  active={panelResize.resizing}
                  {...panelResize.separatorProps}
                />
              ) : null}
              {panel.content}
            </div>
          ) : null}
        </div>
      </div>
    </TooltipProvider>
  );
}

const layerAttributes = (floating: boolean) => (floating ? { [LAYER_ATTRIBUTE]: "", "data-open": "" } : {});

/** Dims what a floating region covers. A press on it closes the region. */
function Scrim({ open, onClose = noop }: { open: boolean; onClose?: (open: boolean) => void }) {
  return (
    <div
      aria-hidden="true"
      className={styles.scrim}
      data-open={open ? "" : undefined}
      // A mouse press closes at once. A touch or pen press closes on its tap instead: the mouse events
      // a tap fires come after the scrim has let go of the pointer, so closing on its pointerdown would
      // leave them (and focus) to whatever lies under it.
      onPointerDown={
        open
          ? (event) => {
              if (event.pointerType === "mouse") onClose(false);
            }
          : undefined
      }
      onClick={open ? () => onClose(false) : undefined}
      // A press on the scrim must not move focus: it goes back to the toggle as the region closes.
      // Chromium moves focus on mousedown, which a cancelled pointerdown would not stop.
      onMouseDown={(event) => event.preventDefault()}
    />
  );
}
