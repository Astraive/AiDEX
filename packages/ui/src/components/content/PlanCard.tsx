"use client";

import { cn } from "cn";
import { useId, useMemo, useState, type ComponentPropsWithRef, type ReactNode } from "react";
import { Button } from "#components/ui/button";
import { CheckIcon, ChevronDownIcon } from "../../icons/interface";
import { ClipboardCheckIcon } from "../../icons/system";
import { Markdown, type MarkdownCodeBlock } from "./Markdown";
import { planLineCount, planPreview, splitPlanMarkdown } from "./planText";

export type PlanStatus = "active" | "superseded" | "completed";

const STATUS: Record<PlanStatus, { label: string; tone: string }> = {
  active: { label: "Active", tone: "text-accent-text" },
  completed: { label: "Completed", tone: "text-success" },
  superseded: { label: "Superseded", tone: "text-muted-foreground" },
};

export type PlanCardProps = Omit<ComponentPropsWithRef<"article">, "children" | "title"> & {
  /** The plan's markdown. A leading heading becomes the card title unless `title` is set. */
  markdown: string;
  /** Overrides the title taken from the plan's first heading ("Proposed plan" when there is none). */
  title?: string;
  status?: PlanStatus;
  /** Footer buttons, e.g. Implement, Implement in a new chat, Copy, Download. */
  actions?: ReactNode;
  /** Compact header controls, e.g. a copy `IconButton`. */
  headerActions?: ReactNode;
  /** Passed to `Markdown`: links in the plan call it and never navigate. */
  onOpenLink?: (url: string) => void;
  codeBlockActions?: (block: MarkdownCodeBlock) => ReactNode;
  /** Plans longer than this many (estimated) lines start collapsed. Default 20. */
  collapseAfterLines?: number;
  /** Lines shown while collapsed. Default 10. */
  previewLines?: number;
  /** Controlled expansion; leave undefined to let the card manage it. */
  expanded?: boolean;
  defaultExpanded?: boolean;
  onExpandedChange?: (expanded: boolean) => void;
  titleLevel?: 2 | 3 | 4;
};

/**
 * A proposed plan: its title and status, the plan itself, and what to do with it. Long plans show the
 * first lines and open with "Show full plan".
 */
export function PlanCard({
  markdown,
  title,
  status = "active",
  actions,
  headerActions,
  onOpenLink,
  codeBlockActions,
  collapseAfterLines = 20,
  previewLines = 10,
  expanded,
  defaultExpanded = false,
  onExpandedChange,
  titleLevel = 3,
  className,
  ...props
}: PlanCardProps) {
  const titleId = useId();
  const bodyId = useId();
  const Title = `h${titleLevel}` as const;
  const parts = useMemo(() => splitPlanMarkdown(markdown), [markdown]);
  const canCollapse = planLineCount(parts.body) > collapseAfterLines;
  const preview = useMemo(
    () => (canCollapse ? planPreview(parts.body, Math.min(previewLines, collapseAfterLines)) : parts.body),
    [canCollapse, parts.body, previewLines, collapseAfterLines],
  );
  const [internal, setInternal] = useState(defaultExpanded);
  const open = expanded ?? internal;
  const collapsed = canCollapse && !open;
  const toggle = () => {
    const next = !open;
    if (expanded === undefined) setInternal(next);
    onExpandedChange?.(next);
  };

  return (
    <article
      aria-labelledby={titleId}
      data-slot="plan-card"
      data-status={status}
      // A replaced plan stays readable but steps back.
      className={cn("min-w-0 overflow-hidden rounded-xl border bg-card text-sm", status === "superseded" && "border-dashed", className)}
      {...props}
    >
      <header className="flex min-h-(--aidex-row-md) min-w-0 items-center gap-2 border-b border-(--aidex-color-border-subtle) py-2 pr-2 pl-4">
        <ClipboardCheckIcon size={16} className="shrink-0 text-muted-foreground" />
        <Title id={titleId} className="m-0 min-w-0 flex-1 truncate text-sm font-semibold">
          <span className="sr-only">Plan: </span>
          {title ?? parts.title ?? "Proposed plan"}
        </Title>
        <span className={cn("inline-flex shrink-0 items-center gap-1 pr-2 text-xs font-medium", STATUS[status].tone)}>
          {status === "completed" ? <CheckIcon size={14} /> : null}
          {STATUS[status].label}
        </span>
        {headerActions ? <div className="flex shrink-0 items-center gap-1">{headerActions}</div> : null}
      </header>
      {parts.body ? (
        <div className={cn("px-4 pt-3 pb-4", status === "superseded" && "text-muted-foreground")}>
          {/* The preview fades out at the end; the button below says in words that there is more. */}
          <div id={bodyId} className={cn("min-w-0", collapsed && "mask-b-from-60%")}>
            <Markdown
              source={collapsed ? preview : parts.body}
              // The heading that became the title is not in the body, so what was under it starts there.
              headingLevelOffset={parts.title === null ? titleLevel : titleLevel - 1}
              onOpenLink={onOpenLink}
              codeBlockActions={codeBlockActions}
            />
          </div>
          {canCollapse ? (
            <Button variant="ghost" size="sm" className="mt-1 -ml-2.5" aria-expanded={open} aria-controls={bodyId} onClick={toggle}>
              {open ? "Show less" : "Show full plan"}
              <ChevronDownIcon className={cn("transition-transform", open && "rotate-180")} />
            </Button>
          ) : null}
        </div>
      ) : null}
      {actions ? (
        <footer className="flex flex-wrap items-center gap-2 border-t border-(--aidex-color-border-subtle) px-4 py-3">{actions}</footer>
      ) : null}
    </article>
  );
}
