import { useState } from "react";
import { AlertDialog } from "@aidex/ui/components";
import { KeyIcon, LockIcon } from "@aidex/ui/icons";
import { IconButton } from "@aidex/ui/primitives";
import { ErrorKind, toAidexError } from "@aidex/client/errors";
import { call } from "@aidex/client/rpc";
import { useThreads } from "../../app/providers/threads";
import { useToast } from "../../app/providers/toast";
import { isBusy } from "../../lib/threads";
import { openUnlockScreen } from "../../lib/unlockScreen";

/** How many threads locking would stop, also those the sidebar does not list; unknown when Core cannot tell. */
async function countBusyThreads(): Promise<number | undefined> {
  try {
    const { runs } = await call("execution.status");
    return new Set(runs.filter(isBusy).map(({ session_id }) => session_id)).size;
  } catch {
    return undefined;
  }
}

function whatLockingEnds(threads: number | undefined): string {
  const unsent = "Text you have not sent is lost.";
  if (threads === undefined) return `Threads that are working or wait for approval are stopped. ${unsent}`;
  if (threads === 1) return `One thread is working or waits for approval. Locking the drive stops it. ${unsent}`;
  return `${threads} threads are working or wait for approval. Locking the drive stops them. ${unsent}`;
}

/** Locks the drive, after a question when that would stop a thread, or leads to the screen that unlocks it. */
export function LockButton() {
  const notify = useToast();
  const locked = useThreads().threads.error?.is(ErrorKind.vaultLocked) ?? false;
  const [question, setQuestion] = useState<string>();
  const [locking, setLocking] = useState(false);
  const [error, setError] = useState<string>();

  /** Resolves with why it failed, if it did. Locked, the app starts over at the screen that unlocks the drive. */
  const lock = (): Promise<string | undefined> =>
    call("vault.lock").then(
      () => {
        openUnlockScreen();
        return undefined;
      },
      (caught) => `The drive could not be locked: ${toAidexError(caught).message}`,
    );
  const press = async () => {
    const threads = await countBusyThreads();
    if (threads !== 0) {
      setError(undefined);
      setQuestion(whatLockingEnds(threads));
      return;
    }
    const failure = await lock();
    if (failure) notify(failure, "danger");
  };
  const confirm = async () => {
    setLocking(true);
    setError(undefined);
    setError(await lock());
    setLocking(false);
  };

  return (
    <>
      <IconButton
        size="sm"
        label={locked ? "Unlock drive" : "Lock drive"}
        icon={locked ? <KeyIcon /> : <LockIcon />}
        onClick={locked ? openUnlockScreen : () => void press()}
      />
      <AlertDialog
        open={question !== undefined}
        title="Lock the drive?"
        description={question}
        confirmLabel="Lock drive"
        busy={locking}
        error={error}
        onConfirm={() => void confirm()}
        onClose={() => setQuestion(undefined)}
      />
    </>
  );
}
