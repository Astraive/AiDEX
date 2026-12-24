import {
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type HTMLAttributes,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { clampWidth, resizeStep, type ResizeEdge, type WidthLimits } from "./shellLayout";

export type ResizeSeparatorOptions = {
  /** The saved width, where a drag starts. */
  width: number;
  limits: WidthLimits;
  edge: ResizeEdge;
  /** The width once a drag or key press ends: save it and pass it back as `width`. */
  onResizeEnd?: (width: number) => void;
  /** Double-click: return to the default width. */
  onReset?: () => void;
};

type Drag = { pointerId: number; startX: number; startWidth: number; last: number };

/**
 * The behaviour of a resize separator: pointer drag, arrow keys, Home and End, and a double-click to
 * reset. `width` follows the interaction at once; the owner hears about it when it ends.
 */
export function useResizeSeparator({ width: saved, limits, edge, onResizeEnd, onReset }: ResizeSeparatorOptions) {
  // The width of a drag or key press, shown until the saved width catches up with it.
  const [shown, setShown] = useState<number | null>(null);
  const [resizing, setResizing] = useState(false);
  const drag = useRef<Drag | null>(null);
  const byKey = useRef(false);
  const width = shown ?? saved;

  useEffect(() => {
    if (!resizing && shown === saved) setShown(null);
  }, [resizing, shown, saved]);

  const endDrag = (event: ReactPointerEvent<HTMLDivElement>) => {
    const current = drag.current;
    if (!current || current.pointerId !== event.pointerId) return;
    drag.current = null;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId);
    setResizing(false);
    if (current.last !== current.startWidth) onResizeEnd?.(current.last);
  };
  const endKeys = () => {
    if (!byKey.current) return;
    byKey.current = false;
    setResizing(false);
    if (shown !== null && shown !== saved) onResizeEnd?.(shown);
  };

  const separatorProps: HTMLAttributes<HTMLDivElement> = {
    onPointerDown: (event) => {
      if (event.button !== 0) return;
      event.preventDefault();
      event.currentTarget.setPointerCapture(event.pointerId);
      event.currentTarget.focus({ preventScroll: true });
      drag.current = { pointerId: event.pointerId, startX: event.clientX, startWidth: width, last: width };
      setResizing(true);
    },
    onPointerMove: (event) => {
      const current = drag.current;
      if (!current || current.pointerId !== event.pointerId) return;
      const moved = event.clientX - current.startX;
      const next = clampWidth(current.startWidth + (edge === "end" ? moved : -moved), limits);
      if (next === current.last) return;
      current.last = next;
      setShown(next);
    },
    onPointerUp: endDrag,
    onPointerCancel: endDrag,
    onLostPointerCapture: endDrag,
    onKeyDown: (event) => {
      const next = resizeStep(event.key, event.shiftKey, width, limits, edge);
      if (next === null) return;
      event.preventDefault();
      byKey.current = true;
      setResizing(true);
      if (next !== width) setShown(next);
    },
    onKeyUp: endKeys,
    onBlur: endKeys,
    onDoubleClick: () => {
      setShown(null);
      onReset?.();
    },
  };

  return { width, resizing, separatorProps };
}

/** The window's CSS width, so the limits follow resizes and zoom. */
export function useViewportWidth(): number {
  return useSyncExternalStore(subscribe, () => window.innerWidth, prerenderedWidth);
}

function subscribe(onChange: () => void): () => void {
  window.addEventListener("resize", onChange);
  return () => window.removeEventListener("resize", onChange);
}

/** Prerendering has no window; a wide one is assumed until hydration reads the real width. */
const prerenderedWidth = () => 1440;
