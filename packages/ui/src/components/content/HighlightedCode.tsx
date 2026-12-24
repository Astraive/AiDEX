"use client";

import { Fragment, useEffect, useState } from "react";
import { useHighlightedCode } from "#hooks/use-highlighted-code";
import { loadHighlighter } from "#lib/highlighter";

/** Characters colored per frame, so long code leaves time for scrolling and typing. */
const STEP = 1500;

/** The end of the line that `index` is in. */
function lineEnd(code: string, index: number): number {
  const next = code.indexOf("\n", index);
  return next < 0 ? code.length : next + 1;
}

/**
 * Code with colors, letter for letter the same text as without them. Loaded with `React.lazy`, so the
 * highlighter and its languages only arrive once there is code to color.
 */
export default function HighlightedCode({ code, language }: { code: string; language: string }) {
  const [ready, setReady] = useState(false);
  useEffect(() => {
    let current = true;
    setReady(false);
    loadHighlighter(language)
      .then(() => current && setReady(true))
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [language]);

  const [reached, setReached] = useState(STEP);
  const end = lineEnd(code, reached);
  useEffect(() => {
    if (!ready || end >= code.length) return;
    const frame = requestAnimationFrame(() => setReached(end + STEP));
    return () => cancelAnimationFrame(frame);
  }, [ready, end, code.length]);

  const colored = code.slice(0, end);
  const lines = useHighlightedCode(colored, language);
  return (
    <>
      {lines.map((line, index) => (
        <Fragment key={index}>
          {index > 0 ? "\n" : null}
          {line}
        </Fragment>
      ))}
      {/* The hook leaves out the line break at the very end. */}
      {colored.endsWith("\n") ? "\n" : null}
      {code.slice(end)}
    </>
  );
}
