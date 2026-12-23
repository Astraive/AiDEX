"use client";

import { Component, lazy, Suspense, useCallback, useEffect, useRef, type ReactNode } from "react";
import { LoaderIcon } from "../icons";
import { countedLines, visibleName, visiblePatch } from "../utils/visibleText";
import { drawableChange, type DrawableChange } from "./approval";
import { EXACT_TEXT, shownName, shownText } from "./ApprovalText";

export type ApprovalFile = {
  path: string;
  /** The change as a unified diff, or null when there is no text to compare. */
  patch: string | null;
  /** What the diff does not say, e.g. "Binary file, so there is no text to compare." */
  note?: string;
};

const ApprovalDiff = lazy(() => import("./ApprovalDiff"));

const KIND: Record<DrawableChange["kind"], string | null> = { changed: null, created: "New file", deleted: "Deleted" };

/** Shows a change as text when the diff view cannot be loaded or cannot draw it. */
class TextOnError extends Component<{ text: ReactNode; children: ReactNode }, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  render() {
    return this.state.failed ? this.props.text : this.props.children;
  }
}

/** Reports once it is on the page. */
function Shown({ onShown }: { onShown: () => void }) {
  useEffect(onShown, [onShown]);
  return null;
}

function Patch({ patch, onShown }: { patch: string; onShown: () => void }) {
  return (
    <pre className={`${EXACT_TEXT} px-3 py-2`}>
      {countedLines(patch)}
      <Shown onShown={onShown} />
    </pre>
  );
}

function ChangedFile({ file, onShown }: { file: ApprovalFile; onShown: () => void }) {
  const path = shownName(file.path);
  const patch = file.patch ? visiblePatch(file.patch) : null;
  const change = patch === null ? null : drawableChange(patch, visibleName(file.path));
  const text = patch === null ? null : <Patch patch={patch} onShown={onShown} />;
  const note = file.note ?? (patch === null ? "There is no text to show for this file." : change ? undefined : "Shown as text, because a diff would not show all of it.");
  return (
    <div role="group" aria-label={`Changes to ${path}`} className="min-w-0 overflow-hidden rounded-lg border bg-card">
      <div className="flex min-w-0 items-start gap-3 bg-popover px-3 py-1.5 text-xs not-last:border-b">
        <p className="min-w-0 flex-1 font-mono font-medium wrap-anywhere whitespace-break-spaces text-foreground">{path}</p>
        {change ? (
          <p className="shrink-0 tabular-nums">
            {KIND[change.kind] ? <span className="mr-2 font-medium text-foreground">{KIND[change.kind]}</span> : null}
            <span className="text-success" aria-label={`${change.additions} added`}>
              +{change.additions}
            </span>{" "}
            <span className="text-destructive" aria-label={`${change.deletions} removed`}>
              −{change.deletions}
            </span>
          </p>
        ) : null}
      </div>
      {note !== undefined ? <p className="px-3 py-2 text-sm wrap-anywhere text-muted-foreground not-last:pb-0">{shownText(note)}</p> : null}
      {change && patch !== null ? (
        <TextOnError text={text}>
          <Suspense
            fallback={
              <p role="status" className="flex items-center gap-2 px-3 py-2 text-sm text-muted-foreground">
                <LoaderIcon size={16} className="animate-spin motion-reduce:animate-none" />
                Loading the change
              </p>
            }
          >
            <ApprovalDiff patch={patch} lines={change.lines} onShown={onShown} />
          </Suspense>
        </TextOnError>
      ) : (
        (text ?? <Shown onShown={onShown} />)
      )}
    </div>
  );
}

/**
 * The files a request would change. Calls `onAllShown` once every change is on the page. It counts the files
 * it was mounted with, so mount it anew (`key`) when they change.
 */
export function ApprovalFiles({ files, onAllShown }: { files: readonly ApprovalFile[]; onAllShown: () => void }) {
  const shown = useRef(new Set<number>());
  const count = files.length;
  const report = useCallback(
    (index: number) => {
      shown.current.add(index);
      if (shown.current.size === count) onAllShown();
    },
    [count, onAllShown],
  );
  return files.map((file, index) => <Reported key={index} index={index} file={file} report={report} />);
}

function Reported({ index, file, report }: { index: number; file: ApprovalFile; report: (index: number) => void }) {
  const onShown = useCallback(() => report(index), [index, report]);
  return <ChangedFile file={file} onShown={onShown} />;
}
