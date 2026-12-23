"use client";

import { parsePatchFiles } from "@pierre/diffs";
import { useEffect, useMemo, useRef, useState } from "react";
import CodeDiffRenderer from "../components/diff/CodeDiffRenderer";

export type ApprovalDiffProps = {
  /** A patch that `drawableChange` accepted, with unseen characters as codes. */
  patch: string;
  /** How many lines must be on the page before the change counts as shown. */
  lines: number;
  onShown: () => void;
};

/** The view gets this long to draw its lines. After that the change is shown as text instead. */
const DRAW_LIMIT_MS = 4000;

function drawnLines(root: ParentNode): number {
  let count = root.querySelectorAll("[data-line]").length;
  for (const element of root.querySelectorAll("*")) if (element.shadowRoot) count += drawnLines(element.shadowRoot);
  return count;
}

/** One file of a request as a colored diff. Loaded on demand, together with the highlighter. */
export default function ApprovalDiff({ patch, lines, onShown }: ApprovalDiffProps) {
  const ref = useRef<HTMLDivElement>(null);
  const [failed, setFailed] = useState(false);
  const fileDiff = useMemo(() => {
    const files = parsePatchFiles(patch, undefined, true).flatMap((entry) => entry.files);
    if (files.length !== 1) throw new Error("A request's patch must hold one file.");
    return files[0];
  }, [patch]);

  // The lines arrive after the first paint. A box that is still empty is not a change anyone has seen.
  useEffect(() => {
    const started = performance.now();
    let frame = 0;
    const check = () => {
      if (ref.current && drawnLines(ref.current) >= lines) onShown();
      else if (performance.now() - started > DRAW_LIMIT_MS) setFailed(true);
      else frame = requestAnimationFrame(check);
    };
    check();
    return () => cancelAnimationFrame(frame);
  }, [lines, onShown, patch]);

  if (failed) throw new Error("The diff view drew nothing.");
  return (
    <div ref={ref}>
      <CodeDiffRenderer fileDiff={fileDiff} layout="unified" />
    </div>
  );
}
