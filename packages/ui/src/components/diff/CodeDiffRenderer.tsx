"use client";

import { FileDiff, type FileDiffMetadata, type FileDiffOptions } from "@pierre/diffs/react";
import { useEffect, useMemo, useRef } from "react";
import type { CodeDiffLayout } from "./CodeDiff";
import styles from "./CodeDiff.module.css";

export type CodeDiffRendererProps = {
  fileDiff: FileDiffMetadata;
  layout: CodeDiffLayout;
  onShown?: () => void;
};

/*
 * Rendering options shared by every diff:
 * - The JavaScript regex engine (`shiki-js`) keeps Shiki off WebAssembly, so the Tauri CSP needs no `wasm-unsafe-eval`.
 * - Themes and grammars load from bundled chunks; nothing is fetched at runtime.
 * - Both themes are the ones code blocks use. With `system` the `color-scheme` of the element picks one, and
 *   it inherits that from the page instead of asking the computer.
 * - Changed rows show the diff tokens as they are; the library would mix them with the background again.
 * - Changed words have a stronger fill, so they are set in the plain text color to stay readable.
 * - The note on a missing line break at the end of a file is as easy to read as the code.
 * - Our header replaces the library's, and long lines wrap so no inner scroller needs keyboard focus.
 * - Classic +/- indicators keep additions and deletions distinguishable without color.
 * - Hunk separators show line ranges; the library's expand controls are mouse-only, so they stay off.
 */
const BASE_OPTIONS = {
  theme: { dark: "github-dark-default", light: "github-light-high-contrast" },
  themeType: "system",
  unsafeCSS: `
    [data-line-type^="change-"] { --mix-light: 0%; --mix-dark: 0%; }
    [data-diff-span], [data-diff-span] * { color: var(--aidex-color-text); }
    [data-no-newline] { padding-inline-start: 2ch; }
    [data-no-newline] span { color: var(--aidex-color-text-secondary); opacity: 1; }
  `,
  preferredHighlighter: "shiki-js",
  disableFileHeader: true,
  overflow: "wrap",
  diffIndicators: "classic",
  hunkSeparators: "metadata",
  lineDiffType: "word-alt",
} as const satisfies FileDiffOptions<undefined, undefined>;

const INHERIT_SCHEME = { colorScheme: "inherit" } as const;

/** Syntax-highlighted diff body. Loaded lazily by `CodeDiff`, and only in the browser. */
export default function CodeDiffRenderer({ fileDiff, layout, onShown }: CodeDiffRendererProps) {
  const shown = useRef(onShown);
  useEffect(() => {
    shown.current = onShown;
  }, [onShown]);
  // One object per layout: the library draws everything again when an option changes.
  const options = useMemo<FileDiffOptions<undefined, undefined>>(
    () => ({
      ...BASE_OPTIONS,
      diffStyle: layout,
      // Also called before the highlighter is ready and after an error, when there are no lines.
      onPostRender: (node, _, phase) => {
        // React can give the same element to the next view, as in Strict Mode. That view would take what is
        // left in it for its own finished work and draw nothing.
        if (phase === "unmount") node.shadowRoot?.replaceChildren();
        else if (node.shadowRoot?.querySelector("[data-line]")) shown.current?.();
      },
    }),
    [layout],
  );
  return (
    <FileDiff
      fileDiff={fileDiff}
      options={options}
      className={styles.surface}
      // Inline because Bun's bundler drops `inherit` for this property from a stylesheet.
      style={INHERIT_SCHEME}
    />
  );
}
