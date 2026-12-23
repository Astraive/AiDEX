import { memo, useCallback, useEffect, useState } from "react";
import { CodeBlock, CodeDiff, Notice } from "@aidex/ui/components";
import { Stack, Text } from "@aidex/ui/primitives";
import type { ApprovalDescription, ApprovalDiff } from "../../lib/approvalDescriptions";
import { RawDisclosure } from "../system/RawDisclosure";

/** A diff that is not drawn after this long is written out as plain text instead. */
const DRAW_TIMEOUT_MS = 5000;

/** Whether the diff goes through `CodeDiff`, which draws it a moment later; the rest is text. */
const isDrawn = (diff: ApprovalDiff): boolean => Boolean(diff.patch) && !diff.cut;

/** Whether `RequestDetails` has to report the request as shown; without a diff to draw it is at once. */
export const needsDrawing = (request: ApprovalDescription): boolean => request.diffs.some(isDrawn);

type DrawnDiffProps = { path: string; patch: string; index: number; onShown: (index: number) => void };

/**
 * A file's diff. `onShown` is called with `index` once its lines are on screen, as plain text when the
 * diff cannot be drawn, so a request is never held back by how it is displayed.
 */
function DrawnDiff({ path, patch, index, onShown }: DrawnDiffProps) {
  const [state, setState] = useState<"drawing" | "drawn" | "late">("drawing");
  useEffect(() => {
    if (state !== "drawing") return onShown(index);
    const timer = setTimeout(() => setState("late"), DRAW_TIMEOUT_MS);
    return () => clearTimeout(timer);
  }, [state, index, onShown]);
  return state === "late" ? (
    <CodeBlock wrap title={path} language="diff" code={patch} />
  ) : (
    <CodeDiff fileName={path} patch={patch} onShown={() => setState("drawn")} />
  );
}

type Props = {
  request: ApprovalDescription;
  tool: string;
  /** Called once every diff of the request is on screen (`needsDrawing`). */
  onShown: () => void;
};

/**
 * What a request would run or change (untrusted text, shown as code that wraps, so none of it is out of
 * view), and the raw request behind a disclosure. Memoized, because a request can be a megabyte and the
 * lists that hold it are read again several times a second. Mount it anew for another request.
 */
export const RequestDetails = memo(function RequestDetails({ request, tool, onShown }: Props) {
  const [waiting] = useState(
    () => new Set(request.diffs.flatMap((diff, index) => (isDrawn(diff) ? [index] : []))),
  );
  const diffShown = useCallback(
    (index: number) => {
      if (waiting.delete(index) && waiting.size === 0) onShown();
    },
    [waiting, onShown],
  );

  return (
    <>
      {request.sections.map((section) => (
        <CodeBlock key={section.title} wrap title={section.title} code={section.text} />
      ))}
      {request.diffs.map((diff, index) => (
        <Stack key={diff.path} gap={2}>
          {!diff.patch ? (
            <Text>{diff.path}</Text>
          ) : isDrawn(diff) ? (
            <DrawnDiff path={diff.path} patch={diff.patch} index={index} onShown={diffShown} />
          ) : (
            <CodeBlock wrap title={diff.path} language="diff" code={diff.patch} />
          )}
          {diff.note ? <Text tone="muted">{diff.note}</Text> : null}
        </Stack>
      ))}
      {request.notes.map((note) => (
        <Text key={note} tone="muted">
          {note}
        </Text>
      ))}
      {request.warnings.map((warning) => (
        <Notice key={warning} tone="warning">
          {warning}
        </Notice>
      ))}
      <RawDisclosure label="Raw request" defaultOpen={request.rawOpen}>
        <CodeBlock wrap title={tool} language="json" code={request.raw} />
      </RawDisclosure>
    </>
  );
});
