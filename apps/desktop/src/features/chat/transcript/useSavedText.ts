import { useCallback, useEffect, useRef, useState } from "react";
import type { ToolDetails } from "@aidex/client/chat";
import { toAidexError } from "@aidex/client/errors";
import type { ContentChunk, HistoryScope } from "@aidex/client/dto/sessions";
import { call } from "@aidex/client/rpc";

/** Most text read at once: more than what almost every result and message holds. */
const READ_BYTES = 512 * 1024;

/** Where a text is saved in full. `key` tells two of them apart. */
export type TextSource = { key: string; read: (offset: number) => Promise<ContentChunk> };

export type SavedTextView = {
  /** What was read so far, or what was there from the start while nothing was. */
  text: string | undefined;
  /** Nothing of the text is missing. */
  isWhole: boolean;
  loading: boolean;
  error?: string;
  /** Reads on. Absent when all of it is there, or while it loads. */
  readMore?: () => void;
};

type Read = { key: string; text: string; next: number | null; error?: string };

/**
 * A text of which a view holds only the start (`excerpt`). It is read from `source` once `enabled`, for
 * example when a row opens. Without a source the excerpt is all there is.
 */
export function useSavedText(source: TextSource | undefined, excerpt: string | undefined, enabled = true): SavedTextView {
  const key = source?.key;
  const [read, setRead] = useState<Read>();
  const [loading, setLoading] = useState<string>();
  const wanted = useRef<string>(undefined);
  const current = read !== undefined && read.key === key ? read : undefined;

  const load = useCallback(async ({ key: of, read: chunkAt }: TextSource, start: string, from: number) => {
    setLoading(of);
    let text = start;
    let next: number | null = from;
    let error: string | undefined;
    try {
      while (next !== null && text.length - start.length < READ_BYTES) {
        const chunk = await chunkAt(next);
        text += chunk.content;
        next = chunk.next_offset;
      }
    } catch (caught) {
      error = toAidexError(caught).message;
    }
    if (wanted.current !== of) return;
    setRead({ key: of, text, next, error });
    setLoading(undefined);
  }, []);

  useEffect(() => {
    if (!source || !enabled || wanted.current === source.key) return;
    wanted.current = source.key;
    void load(source, "", 0);
    // A source with the same key reads the same text.
  }, [key, enabled, load]);
  useEffect(
    () => () => {
      wanted.current = undefined;
    },
    [],
  );

  if (!source) return { text: excerpt, isWhole: true, loading: false };
  const isLoading = enabled && (!current || loading === key);
  const next = current?.next;
  return {
    text: current?.text || excerpt,
    isWhole: current !== undefined && next === null,
    loading: isLoading,
    error: current?.error,
    readMore:
      current && next !== null && next !== undefined && !isLoading ? () => void load(source, current.text, next) : undefined,
  };
}

/** The place of a message in the history of a conversation or of one run. */
export function messageSource(scope: HistoryScope, index: number): TextSource {
  return {
    key: `${scope.session_id ?? ""}|${scope.run_id ?? ""}|${index}`,
    read: (offset) => call("history.read", { ...scope, index, offset }),
  };
}

/** The result of a call, when the row holds only its start. */
export function resultSource(scope: HistoryScope, { result }: ToolDetails): TextSource | undefined {
  return result?.truncated ? messageSource(scope, result.index) : undefined;
}

/** The arguments of a call, when the row holds only their start. */
export function argumentsSource(scope: HistoryScope, { arguments: saved }: ToolDetails): TextSource | undefined {
  if (!saved?.truncated) return undefined;
  const { index, position: call_index } = saved;
  return {
    key: `${scope.session_id ?? ""}|${scope.run_id ?? ""}|${index}|${call_index}`,
    read: (offset) => call("history.read", { ...scope, index, field: "tool_arguments", call_index, offset }),
  };
}

/** Everything a call of `run` came to. What the model read of it leaves out the diff of a change. */
export function wholeResultSource(run: string | undefined, details: ToolDetails): TextSource | undefined {
  const { call_id, result } = details;
  if (!run || !call_id || !result) return undefined;
  const { index: message_index } = result;
  return {
    key: `${run}|${call_id}|${message_index}`,
    read: (offset) => call("run.tool_output", { run_id: run, call_id, message_index, offset }),
  };
}

