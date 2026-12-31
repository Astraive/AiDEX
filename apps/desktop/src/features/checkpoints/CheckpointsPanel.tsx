import { useEffect, useRef, useState } from "react";
import {
  AlertDialog,
  CodeDiff,
  EmptyState,
  InlineCode,
  List,
  ListRow,
  Notice,
  formatByteSize,
  getDiffStats,
} from "@aidex/ui/components";
import { ChevronLeftIcon, HistoryIcon } from "@aidex/ui/icons";
import { Button, Stack, Text } from "@aidex/ui/primitives";
import { visibleName, visibleText } from "@aidex/ui/visible-text";
import { call } from "@aidex/client/rpc";
import { ErrorKind, toAidexError } from "@aidex/client/errors";
import type { Checkpoint } from "@aidex/client/dto/sessions";
import { useToast } from "../../app/providers/toast";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { useBridgeQuery } from "../../hooks/useBridgeQuery";
import { usePoll } from "../../hooks/usePoll";
import { firstControl } from "../../hooks/useRemovalFocus";
import { useRpc } from "../../hooks/useRpc";
import { useSessionUpdates } from "../../hooks/useSessionUpdates";
import { pageRangeLabel } from "../sessions/pageRange";
import { Read } from "../settings/Read";
import {
  newerWindow,
  olderWindow,
  selectionDropped,
  shownWindow,
  type PageWindow,
} from "./checkpointPages";
import { readComparison } from "./compareContent";
import { restoreEffect } from "./restoreEffect";

/**
 * While the session's event stream is down, or a read failed (a locked vault, until it is unlocked
 * again), the panel is re-read this often instead, while the user is present.
 */
const POLL_MS = 5000;

/** The snapshots taken before an agent changed a file of the thread, to compare and restore. */
export function CheckpointsPanel({ threadId }: { threadId: string }) {
  const { connectionKey, daemonRunning } = useAidexStatus();
  const notify = useToast();
  const session = useRpc("conversation.get", { id: threadId });
  const total = session.data?.total_checkpoints;
  const [page, setPage] = useState<PageWindow>(null);
  const shown = shownWindow(page, total ?? 0);
  const listEnabled = total !== undefined;
  const checkpoints = useRpc(
    "checkpoint.list",
    { session_id: threadId, ...shown },
    { enabled: listEnabled },
  );
  const listTotal = checkpoints.data?.total_checkpoints;
  // Kept apart from the list, so re-reading or moving the newest page never closes the selection.
  const [selected, setSelected] = useState<Checkpoint>();
  const compare = useRpc(
    "checkpoint.compare",
    { session_id: threadId, id: selected?.id ?? "" },
    { enabled: !!selected },
  );
  const workspaceId = session.data?.workspace_id;
  const gone = compare.data?.current_digest === "absent";
  const comparison = useBridgeQuery(
    () => readComparison(threadId, workspaceId ?? "", selected!, gone),
    `checkpoint-diff|${connectionKey}|${threadId}|${selected?.id}|${compare.data?.current_digest}`,
    daemonRunning && !!selected && !!workspaceId && compare.data !== undefined,
  );
  const { refetch: refetchSession } = session;
  const { refetch: refetchList } = checkpoints;
  const { refetch: refetchCompare } = compare;
  // Session events (a run editing files) re-read the list and the open file; a poll stands in while
  // the stream is down. After a failed read it re-reads what failed, so the page recovers once the
  // vault is unlocked again (the vault.unlocked event is drive-wide and never reaches this stream).
  const refresh = () => {
    refetchList();
    if (selected) refetchCompare();
  };
  const live = useSessionUpdates(threadId, refresh);
  const recovering = !!session.error || !!checkpoints.error;
  usePoll(
    () => {
      if (session.error) refetchSession();
      else refresh();
    },
    POLL_MS,
    { enabled: recovering || (listEnabled && !live.active) },
  );
  // The newest page is placed by the conversation's count. When the list counts more, re-read the
  // conversation so that page moves on to the new checkpoints; when it counts fewer, re-read the list.
  useEffect(() => {
    if (total === undefined || listTotal === undefined || total === listTotal)
      return;
    if (listTotal > total) refetchSession();
    else refetchList();
  }, [total, listTotal, refetchSession, refetchList]);
  // The restore confirmation; a failed restore is reported inside it.
  const [confirming, setConfirming] = useState(false);
  const [restoreError, setRestoreError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const listed = [...(checkpoints.data?.checkpoints ?? [])].reverse();

  const close = () => {
    setConfirming(false);
    setRestoreError(undefined);
    setSelected(undefined);
  };
  useEffect(() => {
    close();
    setPage(null);
    // close only calls state setters.
  }, [threadId]);
  // The open checkpoint holds decrypted content read under one daemon and vault session: it closes
  // when the daemon changes or stops (its vault is locked) and when a read is refused as locked.
  useEffect(() => {
    close();
  }, [connectionKey, daemonRunning]);
  const lockedOut = selectionDropped(session.error, checkpoints.error, compare.error, comparison.error);
  useEffect(() => {
    if (!lockedOut) return;
    close();
    // The conversation's own read then says why, and clears by itself once the vault is unlocked.
    refetchSession();
  }, [lockedOut, refetchSession]);

  // Focus follows the view: into the opened checkpoint, and back to its row afterwards.
  const backRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const returnTo = useRef<string>(undefined);
  useEffect(() => {
    if (selected) {
      returnTo.current = selected.id;
      backRef.current?.focus();
      return;
    }
    const index = listed.findIndex((checkpoint) => checkpoint.id === returnTo.current);
    if (index < 0 || !listRef.current) return;
    returnTo.current = undefined;
    firstControl(listRef.current.children[index])?.focus();
  }, [selected?.id]);

  const showPage = (next: PageWindow) => {
    close();
    setPage(next);
  };
  const showNewer = () => {
    if (!checkpoints.data) return;
    const next = newerWindow(
      checkpoints.data.total_checkpoints,
      checkpoints.data.next_offset,
    );
    if (next !== undefined) showPage(next);
  };

  const text = comparison.data?.kind === "text" ? comparison.data : undefined;
  const path = selected ? visibleName(selected.path) : "";
  const effect = selected
    ? restoreEffect(
        selected.before_present,
        !gone,
        text ? getDiffStats(path, { oldCode: text.saved, newCode: text.current }) : undefined,
      )
    : "";
  // Only what can be shown, or says that it cannot, may be restored.
  const canRestore = !!compare.data && !compare.data.conflict && comparison.data !== undefined;

  const restore = async () => {
    if (!selected || !canRestore) return;
    setBusy(true);
    setRestoreError(undefined);
    try {
      await call("checkpoint.restore", {
        session_id: threadId,
        id: selected.id,
        expected_digest: selected.after_digest,
      });
      close();
      notify(`Restored ${path}.`, "success");
      refetchSession();
      refetchList();
    } catch (caught) {
      const failure = toAidexError(caught);
      if (failure.kind === ErrorKind.vaultLocked) refetchSession();
      setRestoreError(failure.message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      {selected ? (
        <Stack gap={4}>
          <Stack direction="row">
            <Button ref={backRef} variant="ghost" icon={<ChevronLeftIcon />} onClick={close}>
              All checkpoints
            </Button>
          </Stack>
          <Text>
            <InlineCode>{path}</InlineCode>
          </Text>
          <Read query={compare} what="this checkpoint">
            {({ conflict }) => (
              <Stack gap={4}>
                {conflict ? (
                  <Notice tone="warning">
                    The file changed after this checkpoint. Restore is blocked, so that those changes are
                    kept.
                  </Notice>
                ) : null}
                <Read query={comparison} what="this file">
                  {(data) =>
                    data.kind === "unreadable" ? (
                      <Notice>{data.why}</Notice>
                    ) : (
                      <Stack gap={2}>
                        <Text tone="secondary">
                          From the saved copy to the file as it is now. Added lines are in the current file
                          only, removed lines are in the saved copy only.
                        </Text>
                        <CodeDiff
                          fileName={path}
                          oldCode={visibleText(data.saved)}
                          newCode={visibleText(data.current)}
                        />
                      </Stack>
                    )
                  }
                </Read>
                {conflict ? null : <Text>{effect}</Text>}
                <Stack direction="row">
                  <Button
                    variant="outline"
                    disabled={!canRestore}
                    aria-haspopup="dialog"
                    onClick={() => setConfirming(true)}
                  >
                    Restore file
                  </Button>
                </Stack>
              </Stack>
            )}
          </Read>
        </Stack>
      ) : (
        <Read
          query={{
            data: checkpoints.data,
            error: session.error ?? checkpoints.error,
            loading: session.loading || checkpoints.loading,
            refetch: () => {
              refetchSession();
              refetchList();
            },
          }}
          what="checkpoints"
          isEmpty={(data) => data.total_checkpoints === 0}
          empty={
            <EmptyState
              icon={<HistoryIcon />}
              title="No files changed yet"
              description="A copy of each file is saved here before an agent in this thread changes it."
            />
          }
        >
          {(data) => (
            <Stack gap={4}>
              <List ref={listRef}>
                {listed.map((checkpoint) => (
                  <ListRow
                    key={checkpoint.id}
                    title={visibleName(checkpoint.path)}
                    subtitle={checkpoint.before_present ? "Edited" : "Created"}
                    meta={checkpoint.before_bytes === null ? undefined : [formatByteSize(checkpoint.before_bytes)]}
                    onSelect={() => setSelected(checkpoint)}
                  />
                ))}
              </List>
              {data.checkpoints_truncated ? (
                <Notice>Some checkpoints of this page were left out to fit the response.</Notice>
              ) : null}
              <Stack direction="row" gap={2} align="center" wrap>
                <Button variant="outline" disabled={shown.offset === 0} onClick={() => showPage(olderWindow(shown))}>
                  Older checkpoints
                </Button>
                <Text>{pageRangeLabel(data.offset, listed.length, data.total_checkpoints)}</Text>
                <Button variant="outline" disabled={data.next_offset == null} onClick={showNewer}>
                  Newer checkpoints
                </Button>
              </Stack>
            </Stack>
          )}
        </Read>
      )}
      <AlertDialog
        open={confirming && selected !== undefined}
        title="Restore this file?"
        description={
          <>
            <p>
              <InlineCode>{path}</InlineCode>
            </p>
            <p>{effect}</p>
          </>
        }
        confirmLabel="Restore file"
        busy={busy}
        error={restoreError}
        onConfirm={() => void restore()}
        onClose={() => {
          setConfirming(false);
          setRestoreError(undefined);
        }}
      />
    </>
  );
}
