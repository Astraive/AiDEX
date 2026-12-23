"use client";

import { cn } from "cn";
import { useLayoutEffect, useRef, type ReactNode } from "react";

export type TraceOutputProps = {
  /** What the text is, e.g. "Command", "Output" or "Error". */
  label: string;
  text: string;
  /** The tool is still writing: the newest line stays in view unless the reader scrolled up. */
  live?: boolean;
  tone?: "default" | "danger";
  /** Shown under the text, e.g. "Only the last 200 lines are shown" with a button for the rest. */
  note?: ReactNode;
};

/** Plain text a tool received or wrote, in a box that scrolls on its own. */
export function TraceOutput({ label, text, live = false, tone = "default", note }: TraceOutputProps) {
  const ref = useRef<HTMLPreElement>(null);
  const atEnd = useRef(true);
  useLayoutEffect(() => {
    if (live && atEnd.current && ref.current) ref.current.scrollTop = ref.current.scrollHeight;
  }, [live, text]);
  return (
    <div className="min-w-0 not-last:mb-2">
      <p className="mb-1 text-xs font-medium text-muted-foreground">{label}</p>
      <pre
        ref={ref}
        role="group"
        tabIndex={0}
        aria-label={label}
        className={cn(
          "max-h-64 min-w-0 overflow-auto rounded-md border bg-card px-3 py-2 font-mono text-(length:--aidex-text-xs) leading-5 wrap-anywhere whitespace-pre-wrap outline-none focus-visible:ring-2 focus-visible:ring-ring/50",
          tone === "danger" ? "border-destructive/30 text-destructive" : "text-foreground",
        )}
        onScroll={(event) => {
          const { scrollHeight, scrollTop, clientHeight } = event.currentTarget;
          atEnd.current = scrollHeight - scrollTop - clientHeight < 16;
        }}
      >
        {text}
      </pre>
      {note ? <div className="mt-1 text-xs text-muted-foreground">{note}</div> : null}
    </div>
  );
}
