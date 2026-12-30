import { useEffect, useMemo, useRef, useState } from "react";
import { Notice } from "@aidex/ui/components";
import { Button, Stack, Text } from "@aidex/ui/primitives";
import { toMessages } from "@aidex/client/chat";
import type { HistoryScope } from "@aidex/client/dto/sessions";
import { useRpc } from "../../hooks/useRpc";
import { ArtifactsDialog } from "../chat/artifacts/ArtifactsDialog";
import { useArtifactDownload } from "../chat/artifacts/useArtifactDownload";
import {
  TranscriptProvider,
  type ArtifactRef,
  type TranscriptEnvironment,
} from "../chat/transcript/TranscriptContext";
import { transcriptItems, type TranscriptItem } from "../chat/transcript/transcriptItems";
import { TranscriptRow } from "../chat/transcript/TranscriptRow";
import { useOpenLink } from "../chat/transcript/useOpenLink";
import { pageRangeLabel } from "./pageRange";

/**
 * A session's or run's stored messages, 20 per page, as rows of a transcript. The page is read again
 * whenever `version` changes, which is what the owner knows of the run: it hears of each change itself.
 */
export function HistoryMessages({ scope, version }: { scope: HistoryScope; version?: unknown }) {
  const [offset, setOffset] = useState(0);
  const [artifact, setArtifact] = useState<ArtifactRef | null>(null);
  const history = useRpc("history.list", { ...scope, offset, limit: 20 });
  const openLink = useOpenLink();
  const downloadArtifact = useArtifactDownload();
  const environment = useMemo<TranscriptEnvironment>(
    () => ({ scope, openLink, openArtifact: setArtifact, downloadArtifact }),
    [scope.session_id, scope.run_id, openLink, downloadArtifact],
  );
  const { data, refetch } = history;
  const seen = useRef(version);
  useEffect(() => {
    if (seen.current === version) return;
    seen.current = version;
    refetch();
  }, [version, refetch]);

  const shown = useRef<readonly TranscriptItem[]>([]);
  const items = useMemo(() => {
    // A page may hold a call without its result (or the reverse), so its rows say nothing of how a call went.
    const messages = data ? toMessages({ messages: data.messages, runs: [], approvals: [] }) : [];
    shown.current = transcriptItems({ messages }, shown.current);
    return shown.current;
  }, [data]);
  return (
    <TranscriptProvider value={environment}>
      <Stack gap={4}>
        {history.error && <Notice tone="danger">{history.error.message}</Notice>}
        {items.map((item) => (
          <TranscriptRow key={item.key} item={item} />
        ))}
        <Stack direction="row" gap={2} align="center" wrap>
          <Button variant="outline" disabled={offset === 0} onClick={() => setOffset(Math.max(0, offset - 20))}>
            Previous messages
          </Button>
          {data && <Text>{pageRangeLabel(data.offset, data.messages.length, data.total_messages)}</Text>}
          <Button
            variant="outline"
            disabled={data?.next_offset == null}
            onClick={() => data?.next_offset != null && setOffset(data.next_offset)}
          >
            Next messages
          </Button>
        </Stack>
      </Stack>
      <ArtifactsDialog
        open={artifact !== null}
        sessionId={scope.session_id ?? ""}
        artifact={artifact}
        onClose={() => setArtifact(null)}
        onOpenLink={openLink}
        onDownload={downloadArtifact}
      />
    </TranscriptProvider>
  );
}
