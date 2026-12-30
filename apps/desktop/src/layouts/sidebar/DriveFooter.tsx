import { SettingsIcon } from "@aidex/ui/icons";
import { IconButton } from "@aidex/ui/primitives";
import { SidebarFooter, SidebarStatus } from "@aidex/ui/shell";
import { formatBytes } from "@aidex/client/format";
import { useNavigation } from "../../app/providers/navigation";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { useDriveReport } from "../../hooks/useCoreReports";
import { LockButton } from "./LockButton";

/** The drive and whether AiDEX Core works from it, a way to lock it, and the settings. */
export function DriveFooter({ settingsShortcut }: { settingsShortcut?: string }) {
  const { navigate } = useNavigation();
  const { status, driveRoot, bridgeMissing, daemonRunning } = useAidexStatus();
  const volume = useDriveReport().data?.volume;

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

  return (
    <SidebarFooter
      actions={
        <>
          {daemonRunning ? <LockButton /> : null}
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
