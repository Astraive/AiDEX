import { useRef, useState } from "react";
import { AlertDialog } from "@aidex/ui/components";
import { SidebarLink, SidebarNote } from "@aidex/ui/shell";
import type { SessionSummary } from "@aidex/client/dto/sessions";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { useRemovalFocus } from "../../hooks/useRemovalFocus";
import { shownThreads, threadTitle } from "../../lib/threads";
import { useShell } from "../shell";
import { ReadNotes } from "./ReadNotes";
import { RenameThread } from "./RenameThread";
import { ThreadItem } from "./ThreadItem";
import { useThreadActions } from "./useThreadActions";

type Props = {
  threads: readonly SessionSummary[];
  /** Rows shown before "Show more". */
  limit: number;
};

/** The rows of a project, a space or the chats, and the dialogs their menus open. */
export function ThreadList({ threads, limit }: Props) {
  const { route, replace } = useNavigation();
  const { threads: read, truncated } = useThreads();
  const { newThreadRef } = useShell();
  const [all, setAll] = useState(false);
  const [renaming, setRenaming] = useState<SessionSummary>();
  const [deleting, setDeleting] = useState<SessionSummary>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const rows = useRef(new Map<string, HTMLButtonElement>());
  const shown = all ? threads : shownThreads(threads, limit, route.id);
  const removal = useRemovalFocus(
    shown.map(({ id }) => id),
    (index) => rows.current.get(shown[index]?.id ?? ""),
    () => newThreadRef.current,
  );
  const actions = useThreadActions(removal.removed);

  const remove = async (thread: SessionSummary) => {
    setBusy(true);
    setError(undefined);
    const failure = await actions.remove(thread);
    setBusy(false);
    if (failure) {
      setError(failure);
      return;
    }
    setDeleting(undefined);
    if (route.id === thread.id) replace({ page: "chat" });
  };

  return (
    <>
      <ReadNotes what="Threads" list={read} />
      {shown.map((thread) => (
        <ThreadItem
          key={thread.id}
          thread={thread}
          actions={actions}
          onRename={() => setRenaming(thread)}
          onDelete={() => {
            setError(undefined);
            setDeleting(thread);
          }}
          ref={(row) => {
            if (row) rows.current.set(thread.id, row);
            return () => void rows.current.delete(thread.id);
          }}
        />
      ))}
      {threads.length > shown.length || all ? (
        <SidebarLink
          label={all ? "Show fewer" : `Show ${threads.length - shown.length} more`}
          onSelect={() => setAll(!all)}
        />
      ) : null}
      {read.items && !threads.length ? (
        <SidebarNote>{truncated ? "No recent threads" : "No threads yet"}</SidebarNote>
      ) : null}
      <RenameThread thread={renaming} onRename={actions.rename} onClose={() => setRenaming(undefined)} />
      <AlertDialog
        open={deleting !== undefined}
        title="Delete this thread?"
        description={`${deleting ? threadTitle(deleting) : "This thread"} and its history are deleted for good. Project files are kept.`}
        confirmLabel="Delete thread"
        busy={busy}
        error={error}
        onConfirm={() => deleting && void remove(deleting)}
        onClose={() => setDeleting(undefined)}
        returnFocus={removal.returnFocus}
      />
    </>
  );
}
