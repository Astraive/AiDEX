import { Notice } from "@aidex/ui/components";
import type { TargetInspection } from "@aidex/client/dto/installer";
import { placeName, targetState, type InstallMode } from "../lib/target";
import { ErrorNotice } from "./ErrorNotice";

/** What a person has to know about the chosen place before AiDEX is installed there. */
export function TargetNotices({ mode, target }: { mode: InstallMode; target: TargetInspection }) {
  const { eligible, ineligible_reason, health, health_error, installation } = target;
  if (!eligible)
    return (
      <Notice tone="danger" variant="banner" role="alert">
        {ineligible_reason ?? "AiDEX cannot be installed there."}
      </Notice>
    );
  if (health_error) return <ErrorNotice error={health_error} />;
  return (
    <>
      {installation?.unfinished ? (
        <Notice tone="warning" variant="banner">
          An earlier installation {placeName(mode, target)} did not finish.
          {installation.version ? ` AiDEX ${installation.version} still works.` : ""} Install again to put it in order.
        </Notice>
      ) : installation?.version ? (
        <Notice tone="success" variant="banner">
          {targetState(mode, target)} An upgrade keeps your data.
        </Notice>
      ) : null}
      {installation?.running ? (
        <Notice tone="info">AiDEX is open on this computer. A new version starts the next time you open it.</Notice>
      ) : null}
      {health?.migration_required ? (
        <Notice tone="info">This place was prepared by an older AiDEX. Setup updates it and keeps a copy of the old settings.</Notice>
      ) : null}
    </>
  );
}
