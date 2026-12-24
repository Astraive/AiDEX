import { LockIcon, SettingsIcon } from "@aidex/ui/icons";
import { IconButton } from "@aidex/ui/primitives";
import { SidebarFooter, SidebarStatus } from "@aidex/ui/shell";
import { formatBytes } from "@aidex/client/format";
import { call } from "@aidex/client/rpc";
import { useNavigation } from "../../app/providers/navigation";
import { useToast } from "../../app/providers/toast";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { useDriveReport } from "../../hooks/useCoreReports";

/** The drive and whether AiDEX Core works from it, a way to lock it, and the settings. */
export function DriveFooter({ settingsShortcut }: { settingsShortcut: string }) {
  const { navigate } = useNavigation();
  const { status, driveRoot, bridgeMissing, daemonRunning } = useAidexStatus();
  const volume = useDriveReport().data?.volume;
  const notify = useToast();

  const free = volume?.free_bytes == null ? "" : ` · ${formatBytes(volume.free_bytes)} free`;
  const detail = bridgeMissing
    ? "AiDEX unavailable"
    : !status
      ? "Checking"
      : driveRoot === null
        ? "Not connected"
        : daemonRunning
          ? `Connected${free}`
          : "AiDEX Core stopped";

  const lock = () =>
    void call("vault.lock")
      .then(() => window.location.reload())
      .catch(() => notify("The drive could not be locked. Stop active tasks and try again.", "danger"));

  return (
    <SidebarFooter
      actions={
        <>
          {daemonRunning ? <IconButton size="sm" label="Lock drive" icon={<LockIcon />} onClick={lock} /> : null}
          <IconButton
            size="sm"
            label="Settings"
            icon={<SettingsIcon />}
            shortcut={settingsShortcut}
            onClick={() => navigate({ page: "settings" })}
          />
        </>
      }
    >
      <SidebarStatus
        label={volume?.label || driveRoot || "No drive"}
        detail={detail}
        tone={daemonRunning ? "success" : status && driveRoot !== null ? "warning" : "neutral"}
        onSelect={() => navigate({ page: "settings", tab: "drive" })}
      />
    </SidebarFooter>
  );
}
