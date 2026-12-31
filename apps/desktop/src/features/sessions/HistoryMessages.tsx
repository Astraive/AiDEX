import { useEffect, useMemo, useRef, useState } from "react";
import { Button, Stack, Text } from "@aidex/ui/primitives";
import type { HistoryScope } from "@aidex/client/dto/sessions";
import { usePoll } from "../../hooks/usePoll";
import { useRpc } from "../../hooks/useRpc";
import { ArtifactsDialog } from "../chat/artifacts/ArtifactsDialog";
import { useArtifactDownload } from "../chat/artifacts/useArtifactDownload";
import { Transcript } from "../chat/transcript/Transcript";
import {
  TranscriptProvider,
  type ArtifactRef,
  type TranscriptEnvironment,
} from "../chat/transcript/TranscriptContext";
import { useOpenLink } from "../chat/transcript/useOpenLink";
import { Read } from "../settings/Read";
import { pageRangeLabel } from "./pageRange";

/** How often a live history page is re-read while its run is active. */
const LIVE_REFRESH_MS = 1000;

/**
 * A session's or run's stored messages, 20 per page, rendered as a transcript. While `live` (the
 * run is still active) the page is re-read every second while the user is present (`usePoll`), and
 * once more when it stops. `executing` (the run is executing, not waiting for a person) keeps a
 * visible window re-reading without input, since the daemon holds the vault open for it anyway.
 */
export function HistoryMessages({
  scope,
  live = false,
  executing = false,
}: {
  scope: HistoryScope;
  live?: boolean;
  executing?: boolean;
}) {
  const [offset, setOffset] = useState(0);
  const [artifact, setArtifact] = useState<ArtifactRef | null>(null);
  const history = useRpc("history.list", { ...scope, offset, limit: 20 });
  const openLink = useOpenLink();
  const downloadArtifact = useArtifactDownload();
  const environment = useMemo<TranscriptEnvironment>(
    () => ({ scope, openLink, openArtifact: setArtifact, downloadArtifact }),
    [scope.session_id, scope.run_id, openLink, downloadArtifact],
  );
  const { refetch } = history;
  usePoll(refetch, LIVE_REFRESH_MS, { enabled: live, whileAway: executing });
  // The run stopped: read its final messages once.
  const wasLive = useRef(live);
  useEffect(() => {
    if (wasLive.current && !live) refetch();
    wasLive.current = live;
  }, [live, refetch]);
  return (
    <TranscriptProvider value={environment}>
      <Stack gap={4}>
        <Read
          query={history}
          what="these messages"
          isEmpty={(data) => data.total_messages === 0}
          empty={<Text tone="muted">No messages yet.</Text>}
        >
          {/* A page may hold a call without its result (or the reverse); those rows show no status. */}
          {(data) => <Transcript messages={data.messages} options={{ running: false, complete: false }} />}
        </Read>
        <Stack direction="row" gap={2} align="center" wrap>
          <Button
            variant="outline"
            disabled={offset === 0}
            onClick={() => setOffset(Math.max(0, offset - 20))}
          >
            Previous messages
          </Button>
          {history.data && (
            <Text>
              {pageRangeLabel(history.data.offset, history.data.messages.length, history.data.total_messages)}
            </Text>
          )}
          <Button
            variant="outline"
            disabled={history.data?.next_offset == null}
            onClick={() => setOffset(history.data!.next_offset!)}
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
