import { SidebarNote } from "@aidex/ui/shell";
import { ErrorKind, type AidexError } from "@aidex/client/errors";
import type { Listed } from "../../app/providers/threads";
import { useAidexStatus } from "../../hooks/useAidexStatus";

type Props = {
  /** What did not load, e.g. "Projects". */
  what: string;
  list: Listed<unknown>;
};

/** Why a list of the sidebar shows no rows: it is not read yet, it cannot be, or the drive is locked. */
export function ReadNotes({ what, list }: Props) {
  const { status, daemonRunning } = useAidexStatus();
  if (list.items) return null;
  if (!status) return <SidebarNote>Loading…</SidebarNote>;
  if (!daemonRunning) {
    return <SidebarNote>{status.drive.state === "resolved" ? "AiDEX Core is not running" : "No drive connected"}</SidebarNote>;
  }
  if (!list.error) return <SidebarNote>Loading…</SidebarNote>;
  if (isLocked(list.error)) return <SidebarNote>Locked until the drive is unlocked</SidebarNote>;
  return (
    <SidebarNote tone="danger">
      {what} could not be read: {list.error.message}
    </SidebarNote>
  );
}

const isLocked = (error: AidexError) => error.is(ErrorKind.vaultLocked);
