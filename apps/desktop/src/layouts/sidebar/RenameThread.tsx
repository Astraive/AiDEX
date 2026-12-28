import { useEffect, useState } from "react";
import { Dialog, Notice } from "@aidex/ui/components";
import { Button, Stack, TextField } from "@aidex/ui/primitives";
import type { SessionSummary } from "@aidex/client/dto/sessions";
import { threadTitle } from "../../lib/threads";

type Props = {
  /** The thread to rename; the dialog is open while there is one. */
  thread: SessionSummary | undefined;
  /** Resolves with why it failed, if it did. */
  onRename: (thread: SessionSummary, title: string) => Promise<string | undefined>;
  onClose: () => void;
};

export function RenameThread({ thread, onRename, onClose }: Props) {
  const [title, setTitle] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const id = thread?.id;
  useEffect(() => {
    if (!thread) return;
    setTitle(threadTitle(thread));
    setError(undefined);
    // Only another thread starts over: the list is read again while the user types.
  }, [id]);
  const save = async () => {
    const wanted = title.trim();
    if (!thread || !wanted || busy) return;
    if (wanted === thread.title) {
      onClose();
      return;
    }
    setBusy(true);
    const failure = await onRename(thread, wanted);
    setBusy(false);
    setError(failure);
    if (!failure) onClose();
  };
  return (
    <Dialog open={thread !== undefined} title="Rename thread" onClose={() => !busy && onClose()}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <Stack gap={4}>
          {error && (
            <Notice tone="danger" role="alert">
              {error}
            </Notice>
          )}
          <TextField
            label="Name"
            value={title}
            autoFocus
            onFocus={(event) => event.target.select()}
            onChange={(event) => setTitle(event.target.value)}
          />
          <Stack direction="row" gap={2} justify="end">
            <Button variant="ghost" disabled={busy} onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={busy || !title.trim()} focusableWhenDisabled={busy}>
              Rename
            </Button>
          </Stack>
        </Stack>
      </form>
    </Dialog>
  );
}
