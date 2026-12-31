import { useEffect, useState } from "react";
import { AlertDialog } from "@aidex/ui/components";
import { ChoiceCardGroup, Text } from "@aidex/ui/primitives";
import { toAidexError, type AidexError } from "@aidex/client/errors";
import { call } from "@aidex/client/rpc";
import { useThreads } from "../../app/providers/threads";
import { useToast } from "../../app/providers/toast";
import { countThreads, refusalOf, spaceProblem } from "./spaceText";

type Props = {
  /** The space to delete; the dialog is open while there is one. One that cannot be read has no name. */
  space: { id: string; name?: string } | undefined;
  onClose: () => void;
  /** The space is gone, and with it the row or page that showed it; `withThreads`, so are its threads. */
  onDeleted: (id: string, withThreads: boolean) => void | Promise<void>;
  returnFocus?: () => HTMLElement | null | undefined;
};

/** What the user is asked about: how many threads there are, and the proof that these are meant. */
type Contents = {
  id: string;
  threads: number;
  /** Missing for a space that cannot be read; its threads can only be kept. */
  fingerprint?: string;
};

async function readContents(id: string): Promise<Contents> {
  try {
    const { conversations, delete_fingerprint } = await call("space.get", { id });
    return { id, threads: conversations, fingerprint: delete_fingerprint };
  } catch (caught) {
    if (refusalOf(toAidexError(caught)) !== "unreadable") throw caught;
    const { total_sessions } = await call("conversation.list", { space_id: id, limit: 1 });
    return { id, threads: total_sessions };
  }
}

const problem = (caught: unknown): string => spaceProblem(caught as AidexError);

/** Asks what becomes of the threads, and says exactly what is deleted and what is kept. */
export function DeleteSpaceDialog({ space, onClose, onDeleted, returnFocus }: Props) {
  const { refresh } = useThreads();
  const notify = useToast();
  const [contents, setContents] = useState<Contents>();
  const [threads, setThreads] = useState<"keep" | "delete">("keep");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const id = space?.id;

  // The numbers stay as they were asked about; the fingerprint refuses the answer if they changed.
  useEffect(() => {
    setContents(undefined);
    setThreads("keep");
    setError(undefined);
    if (id === undefined) return;
    let current = true;
    readContents(id).then(
      (read) => current && setContents(read),
      (caught: unknown) => {
        if (!current) return;
        notify(problem(toAidexError(caught)), "danger");
        onClose();
      },
    );
    return () => {
      current = false;
    };
    // Only another space starts over.
  }, [id]);

  const count = contents?.threads ?? 0;
  const deletesThreads = threads === "delete" && count > 0;
  const remove = async () => {
    if (!contents) return;
    setBusy(true);
    setError(undefined);
    try {
      const { id, fingerprint } = contents;
      await call(
        "space.delete",
        deletesThreads && fingerprint !== undefined ? { id, conversations: "delete", fingerprint } : { id },
      );
      await onDeleted(contents.id, deletesThreads);
      onClose();
    } catch (caught) {
      const failure = toAidexError(caught);
      setError(
        refusalOf(failure) === "run_active"
          ? "A thread in this space is working or waiting for you. Stop it first."
          : problem(failure),
      );
      if (refusalOf(failure) === "confirmation_required") {
        setThreads("keep");
        await readContents(contents.id).then(setContents, () => undefined);
      }
    } finally {
      setBusy(false);
      refresh();
    }
  };

  const its = count === 1 ? "Its thread" : `Its ${countThreads(count)}`;
  return (
    <AlertDialog
      open={space !== undefined && contents?.id === id}
      title={space?.name ? `Delete ${space.name}?` : "Delete this space?"}
      description="The space, its instructions and its settings are deleted for good. Projects and their files are kept."
      confirmLabel={deletesThreads ? `Delete space and ${countThreads(count)}` : "Delete space"}
      busy={busy}
      error={error}
      onConfirm={() => void remove()}
      onClose={onClose}
      returnFocus={returnFocus}
    >
      {count === 0 ? (
        <Text tone="secondary">There are no threads in it.</Text>
      ) : contents?.fingerprint === undefined ? (
        <Text tone="secondary">
          {its} {count === 1 ? "is" : "are"} kept, under Projects or Chats.
        </Text>
      ) : (
        <ChoiceCardGroup
          label={count === 1 ? "The thread in it" : `The ${countThreads(count)} in it`}
          variant="rows"
          value={threads}
          onValueChange={setThreads}
          options={[
            {
              value: "keep",
              title: count === 1 ? "Keep the thread" : `Keep the ${countThreads(count)}`,
              description:
                count === 1
                  ? "Back under Projects or Chats, or archived if it is now."
                  : "Back under Projects or Chats. Archived ones stay archived.",
            },
            {
              value: "delete",
              title: count === 1 ? "Delete the thread too" : `Delete the ${countThreads(count)} too`,
              description:
                count === 1
                  ? "With its history, for good."
                  : "With their history, for good. This includes archived ones.",
            },
          ]}
        />
      )}
    </AlertDialog>
  );
}
