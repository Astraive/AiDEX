"use client";

import { createStickToBottom } from "@ui-sdk/core";
import { cn } from "cn";
import {
  memo,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type MouseEvent,
  type ReactNode,
  type Ref,
} from "react";
import { flushSync } from "react-dom";
import { Button } from "#components/ui/button";
import { ArrowUpIcon, LoaderIcon } from "../icons";
import { followEnd } from "./followEnd";
import { firstMountedRow, nextMountedRow, rowBlocks, type RowBlock } from "./mountedRows";

export type MessageScrollerHandle = {
  /** Goes to the end and follows new content again. */
  scrollToLatest: () => void;
  /** Shows a row and stops following; false when no item has that key. */
  scrollToItem: (key: string, options?: { align?: "start" | "center" }) => boolean;
};

export type OlderMessages = {
  /** Whether there is more history above the first item. */
  hasMore: boolean;
  loading: boolean;
  /** Why the last attempt failed, in plain words. Loading then waits for a press. */
  error?: string;
  onLoad: () => void;
};

export type MessageScrollerProps<T> = {
  /** Oldest first. An item that did not change must keep its identity, so its row is not drawn again. */
  items: readonly T[];
  getKey: (item: T) => string;
  /** Draws one row. Keep it stable (`useCallback`): a new function draws every row again. */
  renderItem: (item: T) => ReactNode;
  /** Accessible name, e.g. "Conversation". */
  label: string;
  /** Rows that belong together, such as tool calls in a row, sit closer. */
  isTight?: (item: T, previous: T) => boolean;
  /** Loads history as the reader nears the top. The rows in view stay where they are. */
  older?: OlderMessages;
  /** Opens at this row instead of at the end, e.g. for a search result. */
  initialKey?: string;
  /** Shown after the last row, e.g. a working indicator. */
  footer?: ReactNode;
  ref?: Ref<MessageScrollerHandle>;
  className?: string;
};

/** How close to the end still counts as being there, in pixels. */
const END_THRESHOLD = 24;
/** An opened or closed section has its final height after this long. */
const TOGGLE_MS = 300;
/** History starts to load when its button is this close to the visible part. */
const LOAD_AHEAD = "600px 0px 0px 0px";

function findRow(content: HTMLElement | null, key: string): HTMLElement | null {
  return content?.querySelector<HTMLElement>(`:scope > [data-row="${CSS.escape(key)}"]`) ?? null;
}

type RowProps<T> = { id: string; item: T; tight: boolean; renderItem: (item: T) => ReactNode };

function RowView<T>({ id, item, tight, renderItem }: RowProps<T>) {
  const ref = useRef<HTMLDivElement>(null);
  // A new row is laid out in full once, so the browser knows its height; after that it skips the row
  // while it is off screen. The scroll position is therefore exact from the start, not a guess.
  useEffect(() => {
    let frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() => ref.current?.removeAttribute("data-fresh"));
    });
    return () => cancelAnimationFrame(frame);
  }, []);
  return (
    <div
      ref={ref}
      data-row={id}
      data-fresh=""
      className={cn(
        "mx-auto w-full max-w-(--aidex-chat-max-width) px-4 pb-1 [contain-intrinsic-size:auto_80px] not-data-fresh:[content-visibility:auto]",
        tight ? "pt-0" : "pt-[calc(var(--aidex-transcript-gap)-4px)]",
      )}
    >
      {renderItem(item)}
    </div>
  );
}

const Row = memo(RowView) as typeof RowView;

type BlockProps<T> = Pick<MessageScrollerProps<T>, "items" | "getKey" | "renderItem" | "isTight"> & Pick<RowBlock, "from" | "to">;

function BlockView<T>({ items, from, to, getKey, renderItem, isTight }: BlockProps<T>) {
  return items.slice(from, to).map((item, offset) => {
    const index = from + offset;
    const tight = index > 0 && isTight !== undefined && isTight(item, items[index - 1]);
    const key = getKey(item);
    return <Row key={key} id={key} item={item} tight={tight} renderItem={renderItem} />;
  });
}

/** Whether a block shows the same rows as before; the row above it decides the first row's spacing. */
function sameBlock<T>(before: BlockProps<T>, after: BlockProps<T>): boolean {
  if (before.renderItem !== after.renderItem || before.isTight !== after.isTight || before.getKey !== after.getKey) return false;
  if (before.to - before.from !== after.to - after.from) return false;
  for (let offset = -1; offset < after.to - after.from; offset += 1) {
    if (before.items[before.from + offset] !== after.items[after.from + offset]) return false;
  }
  return true;
}

const Block = memo(BlockView, sameBlock) as unknown as typeof BlockView;

function LoadOlder({ older, ready }: { older: OlderMessages; ready: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  const onLoad = useRef(older.onLoad);
  useLayoutEffect(() => {
    onLoad.current = older.onLoad;
  });
  const waiting = ready && older.hasMore && !older.loading && older.error === undefined;
  useEffect(() => {
    const target = ref.current;
    if (!waiting || !target) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (!entries.some((entry) => entry.isIntersecting)) return;
        observer.disconnect();
        onLoad.current();
      },
      { root: target.closest("[data-chat-viewport]"), rootMargin: LOAD_AHEAD },
    );
    observer.observe(target);
    return () => observer.disconnect();
  }, [waiting]);

  if (!older.hasMore && !older.loading) return null;
  return (
    <div ref={ref} className="flex flex-col items-center gap-1 px-4 pt-3 text-xs text-muted-foreground">
      {older.error !== undefined ? <p role="alert">{older.error}</p> : null}
      <Button variant="ghost" size="sm" disabled={older.loading} onClick={older.onLoad}>
        {older.loading ? <LoaderIcon className="animate-spin motion-reduce:animate-none" /> : null}
        {older.loading ? "Loading earlier messages" : older.error !== undefined ? "Try again" : "Load earlier messages"}
      </Button>
    </div>
  );
}

/**
 * The transcript's scroll area. It opens at the newest message and follows new content until the reader
 * scrolls up; then the rows in view stay put, whatever is added above or below, and "Jump to latest"
 * leads back. Long histories stay smooth: rows are added over several frames, the newest first, and the
 * browser skips the ones off screen.
 */
export function MessageScroller<T>({
  items,
  getKey,
  renderItem,
  label,
  isTight,
  older,
  initialKey,
  footer,
  ref,
  className,
}: MessageScrollerProps<T>) {
  const viewportRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const [stick] = useState(() => createStickToBottom({ initial: initialKey === undefined, threshold: END_THRESHOLD }));
  const { following, atBottom, unseen } = useSyncExternalStore(stick.subscribe, stick.get, stick.get);

  const keys = useMemo(() => items.map(getKey), [items, getKey]);
  const [firstKey, setFirstKey] = useState<string>();
  const start = firstMountedRow(keys, firstKey, initialKey);
  const complete = start === 0;
  // The row the blocks are counted from: the first one ever shown, or another one once that is gone.
  const [originKey, setOriginKey] = useState<string>();
  const known = originKey === undefined ? -1 : keys.indexOf(originKey);
  const origin = known < 0 ? start : known;

  useLayoutEffect(() => {
    if (keys.length === 0) return;
    setFirstKey(keys[start]);
    setOriginKey(keys[origin]);
  }, [keys, start, origin]);

  // The scroll position moves in whole pixels, rows have fractions of one. What is left over each time rows
  // are added above would add up to a visible shift, so it is carried along until it is a pixel.
  const leftOver = useRef(0);
  useEffect(() => {
    if (complete) return;
    const frame = requestAnimationFrame(() => {
      const first = findRow(contentRef.current, keys[start]);
      const top = first?.getBoundingClientRect().top ?? 0;
      flushSync(() => setFirstKey(keys[nextMountedRow(start)]));
      // After `stick`, which hears of new rows in a microtask as well and moves the view along with them.
      queueMicrotask(() => {
        if (!first?.isConnected || !viewportRef.current || stick.get().following) return;
        leftOver.current += first.getBoundingClientRect().top - top;
        const pixels = Math.trunc(leftOver.current);
        if (pixels === 0) return;
        viewportRef.current.scrollTop += pixels;
        leftOver.current -= pixels;
      });
    });
    return () => cancelAnimationFrame(frame);
  }, [complete, keys, start, stick]);

  useLayoutEffect(() => followEnd(stick, viewportRef.current!), [stick]);

  const showRow = (key: string, align: "start" | "center" = "start") => {
    const viewport = viewportRef.current;
    const row = findRow(contentRef.current, key);
    if (!viewport || !row) return false;
    stick.release();
    const top = row.getBoundingClientRect().top - viewport.getBoundingClientRect().top + viewport.scrollTop;
    const lead = align === "center" ? Math.max(0, (viewport.clientHeight - row.offsetHeight) / 2) : 0;
    viewport.scrollTop = top - lead;
    return true;
  };

  // The first rows may arrive after the list itself, so the opening position waits for its row.
  const placed = useRef(initialKey === undefined);
  useLayoutEffect(() => {
    if (!placed.current && initialKey !== undefined) placed.current = showRow(initialKey);
  });

  useImperativeHandle(ref, () => ({
    scrollToLatest: () => stick.scrollToBottom(),
    scrollToItem: (key, { align } = {}) => {
      const index = keys.indexOf(key);
      if (index < 0) return false;
      if (index < start) flushSync(() => setFirstKey(keys[nextMountedRow(index)]));
      return showRow(key, align);
    },
  }));

  // Opening a section near the end would push its own header out of view while following. Hold the view
  // still instead, and follow again when the end is still in sight afterwards.
  const holdWhileToggling = (event: MouseEvent<HTMLDivElement>) => {
    if (!(event.target instanceof Element) || !event.target.closest("[aria-expanded]")) return;
    if (!stick.get().following) return;
    stick.release();
    window.setTimeout(() => {
      if (stick.get().atBottom) stick.scrollToBottom();
    }, TOGGLE_MS);
  };

  // Screen readers hear what arrives at the end, not the history being filled in above.
  const filling = !complete || older?.loading === true;
  const [quiet, setQuiet] = useState(true);
  useEffect(() => {
    if (filling) {
      setQuiet(true);
      return;
    }
    const timer = window.setTimeout(() => setQuiet(false), 500);
    return () => window.clearTimeout(timer);
  }, [filling]);

  return (
    <div data-slot="message-scroller" className={cn("relative flex min-h-0 min-w-0 flex-1 flex-col", className)}>
      <div
        ref={viewportRef}
        role="region"
        aria-label={label}
        tabIndex={0}
        data-chat-viewport=""
        data-following={following}
        className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-contain outline-none focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:ring-inset"
        onClickCapture={holdWhileToggling}
      >
        <div ref={contentRef} role="log" aria-live={quiet ? "off" : "polite"} aria-label={label}>
          {/* `display: contents` keeps these two out of the rows the reader's place is measured from. */}
          <div className="contents">{older ? <LoadOlder older={older} ready={complete} /> : null}</div>
          {rowBlocks(start, items.length, origin).map(({ id, from, to }) => (
            <Block key={id} items={items} from={from} to={to} getKey={getKey} renderItem={renderItem} isTight={isTight} />
          ))}
          <div className="contents">
            {footer ? <div className="mx-auto w-full max-w-(--aidex-chat-max-width) px-4 pt-2">{footer}</div> : null}
            <div aria-hidden="true" className="h-4" />
          </div>
        </div>
      </div>
      {!following && !atBottom ? (
        <Button
          variant="outline"
          size="sm"
          className="absolute bottom-3 left-1/2 -translate-x-1/2 rounded-full bg-popover px-3 shadow-md active:not-aria-[haspopup]:translate-y-0 dark:bg-popover dark:hover:bg-muted"
          onClick={() => {
            stick.scrollToBottom();
            viewportRef.current?.focus({ preventScroll: true });
          }}
        >
          <ArrowUpIcon className="rotate-180" />
          Jump to latest
          {unseen ? (
            <span className="ml-0.5 size-1.5 rounded-full bg-primary">
              <span className="sr-only">, new messages below</span>
            </span>
          ) : null}
        </Button>
      ) : null}
    </div>
  );
}
