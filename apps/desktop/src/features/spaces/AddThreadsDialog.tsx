import { useEffect, useMemo, useState } from "react";
import { Dialog, Notice } from "@aidex/ui/components";
import { Button, CheckboxGroup, SearchField, Stack, Text } from "@aidex/ui/primitives";
import type { SessionSummary } from "@aidex/client/dto/sessions";
import type { SpaceSummary } from "@aidex/client/dto/spaces";
import { readThreads, useThreads } from "../../app/providers/threads";
import { useToast } from "../../app/providers/toast";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { useBridgeQuery } from "../../hooks/useBridgeQuery";
import { heldBecause, lastActivity, shortAge, threadTitle } from "../../lib/threads";
import { moveThread } from "./moveThread";
import { countThreads } from "./spaceText";

type Props = {
  space: SpaceSummary;
  open: boolean;
  onClose: () => void;
};

/** Shown at once; the search narrows down to the others. */
const SHOWN = 50;

/** Picks threads that are already there, several at a time, to move into the space. */
export function AddThreadsDialog({ space, open, onClose }: Props) {
  const { threads, projects, spaces, truncated, refresh } = useThreads();
  const notify = useToast();
  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState<readonly string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  useEffect(() => {
    if (!open) return;
    setQuery("");
    setPicked([]);
    setError(undefined);
  }, [open]);

  // The sidebar only reads the newest ones.
  const { connectionKey } = useAidexStatus();
  const older = useBridgeQuery(() => readThreads(Infinity), `${connectionKey}|every thread`, open && truncated);
  const all = older.data?.threads ?? threads.items;

  const candidates = useMemo(
    () =>
      (all ?? [])
        .filter((thread) => !thread.locked && thread.space_id !== space.id)
        .sort((a, b) => lastActivity(b) - lastActivity(a)),
    [all, space.id],
  );
  const needle = query.trim().toLowerCase();
  const found = candidates.filter((thread) => threadTitle(thread).toLowerCase().includes(needle));
  // What was picked stays in sight and can be taken back, whatever was typed since.
  const shown = found.filter((thread, index) => index < SHOWN || picked.includes(thread.id));
  const chosen = candidates.filter(({ id }) => picked.includes(id));
  const now = Date.now();
  /** Why no thread is shown. The notices below say what could not be read, or is still being read. */
  const whyNone = (): string | undefined => {
    if (shown.length) return undefined;
    if (!all) return threads.error ? undefined : "Loading…";
    if (candidates.length) return "No threads match this search.";
    if (!all.length) return "There are no threads to add yet.";
    if (truncated && !older.data) return undefined;
    return "Every thread that is not archived is in this space already.";
  };
  const none = whyNone();

  const placeOf = (thread: SessionSummary) =>
    spaces.items?.find(({ id }) => id === thread.space_id)?.name ??
    projects.items?.find(({ id }) => id === thread.workspace_id)?.name ??
    "Chats";

  const add = async () => {
    setBusy(true);
    setError(undefined);
    const failed: SessionSummary[] = [];
    let problem = "";
    for (const thread of chosen) {
      await moveThread(thread, space.id).catch(({ message }: Error) => {
        failed.push(thread);
        problem = message;
      });
    }
    setBusy(false);
    refresh();
    const moved = chosen.length - failed.length;
    if (moved) notify(`Moved to ${space.name}: ${countThreads(moved)}`);
    if (!failed.length) {
      onClose();
      return;
    }
    setPicked(failed.map(({ id }) => id));
    setError(`${failed.map(threadTitle).join(", ")}: ${problem}`);
  };

  return (
    <Dialog
      open={open}
      title={`Add threads to ${space.name}`}
      description="A thread is in one space at most, so one from another space moves here."
      onClose={() => !busy && onClose()}
      footer={
        <Stack direction="row" gap={2} justify="end">
          <Button variant="ghost" disabled={busy} onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" disabled={busy || !chosen.length} focusableWhenDisabled={busy} onClick={() => void add()}>
            {busy ? "Adding…" : chosen.length ? `Add ${countThreads(chosen.length)}` : "Add threads"}
          </Button>
        </Stack>
      }
    >
      <Stack gap={3}>
        <SearchField
          label="Search threads"
          placeholder="Search threads…"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
        {error ? (
          <Notice tone="danger" role="alert">
            {error}
          </Notice>
        ) : null}
        {shown.length ? (
          <CheckboxGroup
            label="Threads"
            labelVisibility="hidden"
            value={picked}
            onValueChange={setPicked}
            options={shown.map((thread) => {
              const held = heldBecause(thread);
              return {
                value: thread.id,
                title: threadTitle(thread),
                description: held ?? placeOf(thread),
                meta: shortAge(lastActivity(thread), now),
                disabled: busy || held !== undefined,
              };
            })}
          />
        ) : null}
        {none ? <Text tone="muted">{none}</Text> : null}
        {found.length > shown.length ? (
          <Text tone="muted">{countThreads(found.length - shown.length)} more. Search to find them.</Text>
        ) : null}
        {older.loading ? <Text tone="muted">Reading older threads…</Text> : null}
        {threads.error && !all ? (
          <Notice tone="danger">The threads could not be read: {threads.error.message}</Notice>
        ) : null}
        {older.error ? <Notice tone="danger">Older threads could not be read: {older.error.message}</Notice> : null}
      </Stack>
    </Dialog>
  );
}
