"use client";

import { useEffect, useRef, useState, type ReactNode } from "react";
import { Button } from "#components/ui/button";
import { overflowEdges, type OverflowEdges } from "../utils/useOverflowEdges";
import { countedLines, visibleName, visibleText } from "../utils/visibleText";

/** Text of a request as the card shows it: unseen characters as codes, and long runs of empty lines counted. */
export const shownText = (text: string): string => countedLines(visibleText(text));
/** Like `shownText`, for commands, paths and names: spaces other than the ordinary one are codes too. */
export const shownName = (text: string): string => countedLines(visibleName(text));

/** Text of a request: long lines wrap, and every space takes up its room, also at the end of a line. */
export const EXACT_TEXT =
  "min-w-0 font-mono text-(length:--aidex-text-code) leading-(--aidex-code-line-height) wrap-anywhere whitespace-break-spaces text-foreground";

/** A titled box with a command, an address or other input, in full. */
export function ExactText({ title, text }: { title: string; text: string }) {
  return (
    <div role="group" aria-label={title} className="min-w-0 overflow-hidden rounded-lg border bg-popover">
      <p className="border-b border-(--aidex-color-border-subtle) px-3 py-1 text-xs font-medium wrap-anywhere text-muted-foreground">
        {title}
      </p>
      <pre className={`${EXACT_TEXT} px-3 py-2`}>{text}</pre>
    </div>
  );
}

const NOTHING_CUT: OverflowEdges = { start: false, end: false };

/**
 * The body of a request. A long one scrolls inside the card, so what is asked and the answers stay next to
 * each other. While a part of it is out of view, a line below says so and can show all of it at once.
 */
export function RequestBody({ children }: { children: ReactNode }) {
  const viewportRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const [cut, setCut] = useState(NOTHING_CUT);
  const [full, setFull] = useState(false);
  useEffect(() => {
    const viewport = viewportRef.current;
    const content = contentRef.current;
    if (!viewport || !content || full) return;
    const update = () => {
      const next = overflowEdges(viewport.scrollTop, viewport.clientHeight, viewport.scrollHeight);
      setCut((current) => (current.start === next.start && current.end === next.end ? current : next));
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(viewport);
    observer.observe(content);
    viewport.addEventListener("scroll", update, { passive: true });
    return () => {
      observer.disconnect();
      viewport.removeEventListener("scroll", update);
    };
  }, [full]);

  const scrolls = !full && (cut.start || cut.end);
  return (
    <div className="min-w-0">
      <div
        ref={viewportRef}
        role="group"
        aria-label="Request details"
        // In the Tab order while it scrolls, so the keyboard can scroll it.
        tabIndex={scrolls ? 0 : -1}
        className={`min-w-0 rounded-lg outline-none focus-visible:ring-2 focus-visible:ring-ring ${full ? "" : "max-h-[min(52vh,520px)] overflow-y-auto"}`}
      >
        <div ref={contentRef} className="flex min-w-0 flex-col gap-3">
          {children}
        </div>
      </div>
      {scrolls ? (
        <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1 border-t pt-2 text-warning">
          <p className="min-w-0 flex-1 basis-48 font-medium">
            {cut.end ? "This request goes on below. Scroll to read the rest." : "This is the end of the request."}
          </p>
          <Button
            variant="ghost"
            size="sm"
            aria-expanded={false}
            onClick={() => {
              viewportRef.current?.focus({ preventScroll: true });
              setFull(true);
            }}
          >
            Show all of it
          </Button>
        </div>
      ) : null}
    </div>
  );
}
