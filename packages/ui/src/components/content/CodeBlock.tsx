"use client";

import { cn } from "cn";
import {
  Component,
  lazy,
  Suspense,
  useEffect,
  useRef,
  useState,
  type ComponentPropsWithRef,
  type ReactNode,
  type RefObject,
} from "react";

export type CodeBlockProps = Omit<ComponentPropsWithRef<"figure">, "children"> & {
  code: string;
  title?: string;
  /** Shown as a label. A language the highlighter knows also colors the code. */
  language?: string;
  /** Header controls, e.g. a copy `IconButton`. */
  actions?: ReactNode;
  /** Breaks long lines and titles instead of scrolling, for text a person must see all of. */
  wrap?: boolean;
};

/** Longer code stays plain: its many colored parts would slow the page down. */
const HIGHLIGHT_LIMIT = 60_000;
/** Code is colored when it is this close to the visible part of the page. */
const HIGHLIGHT_AHEAD = "400px";

const HighlightedCode = lazy(() => import("./HighlightedCode"));

/** Shows the plain code when the highlighter could not be loaded. */
class PlainOnError extends Component<{ plain: string; children: ReactNode }, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  render() {
    return this.state.failed ? this.props.plain : this.props.children;
  }
}

/** True from the first time the element comes near the visible part of the page. */
function useSeen(ref: RefObject<Element | null>, enabled: boolean): boolean {
  const [seen, setSeen] = useState(false);
  useEffect(() => {
    const target = ref.current;
    if (!enabled || seen || !target) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) setSeen(true);
      },
      { rootMargin: HIGHLIGHT_AHEAD },
    );
    observer.observe(target);
    return () => observer.disconnect();
  }, [enabled, ref, seen]);
  return seen;
}

/**
 * Code that scrolls sideways or wraps, with an optional title, language and header controls. The text is
 * there at once; colors follow when the block is near the visible part of the page and change nothing in its
 * layout.
 */
export function CodeBlock({ code, title, language, actions, wrap = false, className, ...props }: CodeBlockProps) {
  const preRef = useRef<HTMLPreElement>(null);
  const colored = Boolean(language) && code.length <= HIGHLIGHT_LIMIT;
  const seen = useSeen(preRef, colored);
  return (
    <figure
      aria-label={title ?? (language ? `${language} code` : "Code")}
      data-slot="code"
      className={cn("m-0 min-w-0 overflow-hidden rounded-lg border bg-card", className)}
      {...props}
    >
      {title || language || actions ? (
        <div className="flex min-h-(--aidex-row-sm) items-center gap-3 border-b border-(--aidex-color-border-subtle) pr-1 pl-3 text-xs text-muted-foreground">
          {title ? (
            <span className={cn("min-w-0 flex-1 font-medium text-foreground", wrap ? "py-1 wrap-anywhere" : "truncate")}>{title}</span>
          ) : null}
          {language ? <span className="shrink-0">{language}</span> : null}
          {actions ? <div className="ml-auto flex shrink-0 items-center gap-1">{actions}</div> : null}
        </div>
      ) : null}
      <pre
        ref={preRef}
        // The keyboard scrolls long lines sideways. With `wrap` there is nothing to scroll.
        tabIndex={wrap ? undefined : 0}
        className={cn(
          "px-3.5 py-3 font-mono text-(length:--aidex-text-code) leading-(--aidex-code-line-height) [tab-size:2] text-foreground [font-variant-ligatures:none] outline-none focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:ring-inset",
          wrap ? "wrap-anywhere whitespace-break-spaces" : "overflow-x-auto",
        )}
      >
        <code data-language={language}>
          {colored && seen ? (
            <PlainOnError plain={code}>
              <Suspense fallback={code}>
                <HighlightedCode code={code} language={language!} />
              </Suspense>
            </PlainOnError>
          ) : (
            code
          )}
        </code>
      </pre>
    </figure>
  );
}
