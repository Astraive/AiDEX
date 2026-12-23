"use client";

import { cn } from "cn";
import { Children, isValidElement, useState, type ComponentPropsWithRef, type ReactNode } from "react";
import {
  Trace,
  TraceCollapsible,
  TraceCollapsibleContent,
  TraceCollapsibleTrigger,
  TraceIcon,
  TraceLine,
  TraceTitle,
} from "#components/ui/trace";
import { useDisclosure, type DisclosureProps } from "./useDisclosure";

export type ToolTraceStatus = "pending" | "running" | "completed" | "failed" | "cancelled";

export type ToolTraceProps = Omit<ComponentPropsWithRef<"div">, "children"> &
  DisclosureProps & {
    /** Tool glyph, e.g. a globe for web search. */
    icon?: ReactNode;
    /** What happened, e.g. "Searched the web" or "Read example.com". */
    label: ReactNode;
    /** Muted text after the label, e.g. the query; cut to one line. */
    secondary?: ReactNode;
    status?: ToolTraceStatus;
    /** Status words, e.g. "Exit code 1". */
    statusText?: string;
    /** Content after the header that does not open the row, e.g. elapsed time or a button. */
    trailing?: ReactNode;
    /** Detail the row opens to; without it the row is a plain line. */
    children?: ReactNode;
  };

/** `shown` words are visible; the others are only spoken, because the row already looks that way. */
const STATUS: Record<ToolTraceStatus, { words: string | null; shown: boolean }> = {
  pending: { words: "Waiting", shown: true },
  running: { words: "Running", shown: false },
  completed: { words: null, shown: false },
  failed: { words: "Failed", shown: true },
  cancelled: { words: "Stopped", shown: true },
};

/** Marks for `TraceLine`, which knows three states. */
const LINE_STATUS: Partial<Record<ToolTraceStatus, "running" | "error">> = { running: "running", failed: "error" };

/**
 * One tool call as a single quiet line: icon, what it did, a muted detail, and its state in words. With
 * `children` the line opens to the detail below it. The detail is drawn the first time the row opens, so
 * detail that loads more waits until someone asks for it. After that it stays in the page, hidden, where
 * the browser's search still finds it and opens the row.
 */
export function ToolTrace({
  icon,
  label,
  secondary,
  status = "completed",
  statusText,
  trailing,
  children,
  expanded,
  defaultExpanded,
  onExpandedChange,
  className,
  ...props
}: ToolTraceProps) {
  const [open, setOpen] = useDisclosure({ expanded, defaultExpanded, onExpandedChange });
  // Set while rendering, not in an effect, so the first open already has its detail to show.
  const [visited, setVisited] = useState(open);
  if (open && !visited) setVisited(true);
  const hasDetail = children !== undefined && children !== null && children !== false;
  const words = statusText ?? STATUS[status].words;

  const line = (
    <TraceLine status={LINE_STATUS[status]} className="min-h-(--aidex-control-xs)">
      {icon ? <TraceIcon>{icon}</TraceIcon> : null}
      <TraceTitle className={cn("shrink-0", secondary ? "max-w-[70%]" : "max-w-full shrink")}>{label}</TraceTitle>
      {/* Spoken separators: the parts would otherwise run together in the accessible name. */}
      {secondary ? (
        <span className="min-w-0 truncate text-muted-foreground">
          <span className="sr-only">, </span>
          {secondary}
        </span>
      ) : null}
      {words ? (
        <span className={STATUS[status].shown ? "shrink-0 text-xs font-medium" : "sr-only"}>
          <span className="sr-only">, </span>
          {words}
        </span>
      ) : null}
    </TraceLine>
  );
  const after = trailing ? (
    <div className="flex shrink-0 items-center gap-1 text-xs text-muted-foreground tabular-nums">{trailing}</div>
  ) : null;

  if (!hasDetail) {
    return (
      <Trace data-status={status} className={cn("flex-row items-center", className)} {...props}>
        {line}
        {after}
      </Trace>
    );
  }
  return (
    <TraceCollapsible data-status={status} className={className} {...props} open={open} onOpenChange={(next) => setOpen(next)}>
      <div className="flex min-w-0 items-center gap-2">
        <TraceCollapsibleTrigger>{line}</TraceCollapsibleTrigger>
        {after}
      </div>
      <TraceCollapsibleContent hiddenUntilFound className="select-text text-sm">
        {visited ? children : null}
      </TraceCollapsibleContent>
    </TraceCollapsible>
  );
}

export type TraceGroupProps = Omit<ToolTraceProps, "secondary" | "children"> & {
  /** The `ToolTrace` rows, shown indented when the group is open. */
  children: ReactNode;
};

/**
 * Several tool calls under one line, e.g. "Read 6 files". Its `status` sums up the calls: `running` while
 * one runs, `failed` when one failed.
 */
export function TraceGroup({ children, ...props }: TraceGroupProps) {
  return (
    <ToolTrace {...props}>
      <div role="list" className="flex min-w-0 flex-col gap-1">
        {Children.toArray(children).map((child, index) => (
          <div role="listitem" key={isValidElement(child) && child.key !== null ? child.key : index} className="min-w-0">
            {child}
          </div>
        ))}
      </div>
    </ToolTrace>
  );
}

/** "Searched the web" for one search, "Searched the web N times" for more. */
export function webSearchSummary(count: number): string {
  return count > 1 ? `Searched the web ${count} times` : "Searched the web";
}
