import type { Ref } from "react";
import { RunStatus, formatDuration } from "@aidex/ui/chat";
import { EyeIcon, EyeOffIcon, RefreshIcon, StopIcon } from "@aidex/ui/icons";
import { Button } from "@aidex/ui/primitives";
import { useNow } from "../../../hooks/useNow";
import type { RunView } from "./runView";

type Props = {
  view: RunView;
  /** An action of the thread is on its way. */
  isBusy: boolean;
  /** AiDEX Core answers, so connecting again can work. */
  canConnect: boolean;
  /** Stop, while there is a run to stop. */
  stopRef: Ref<HTMLButtonElement>;
  /** Ends the work. */
  onStop: () => void;
  /** Leaves the work going, and shows no more of it. */
  onLeave: () => void;
  /** Shows it again: what happened meanwhile, and what happens now. */
  onFollow: () => void;
};

/** How long a run has been going on. Its own component, so that only the clock is drawn each second. */
function Working({ since, ...props }: { since: number; actions: React.ReactNode }) {
  const now = useNow(1000);
  return <RunStatus state="working" label="Working" elapsed={formatDuration(Math.max(0, now - since))} {...props} />;
}

/** One line over the composer: what the thread is doing, and Stop, Stop following, or how to see it again. */
export function ThreadStatus({ view, isBusy, canConnect, stopRef, onStop, onLeave, onFollow }: Props) {
  const stop = (
    <Button ref={stopRef} size="sm" variant="outline" icon={<StopIcon />} disabled={isBusy} onClick={onStop}>
      Stop
    </Button>
  );
  const followed = (
    <>
      <Button size="sm" variant="ghost" icon={<EyeOffIcon />} disabled={isBusy} onClick={onLeave}>
        Stop following
      </Button>
      {stop}
    </>
  );
  switch (view.state) {
    case "idle":
      return null;
    case "sending":
      return <RunStatus state="working" label="Sending" />;
    case "working":
      return <Working since={view.run.created_at} actions={followed} />;
    case "waiting":
      return (
        <RunStatus
          state="waiting"
          label={view.waiting > 1 ? `Waiting for ${view.waiting} answers` : "Waiting for your answer"}
          detail="The work goes on after that."
          actions={followed}
        />
      );
    case "away":
      return (
        <RunStatus
          state="away"
          label="Not following"
          detail="The work goes on, but new steps do not show here."
          actions={
            <>
              <Button size="sm" variant="outline" icon={<EyeIcon />} disabled={isBusy} onClick={onFollow}>
                Follow again
              </Button>
              {stop}
            </>
          }
        />
      );
    case "lost":
      return (
        <RunStatus
          state="lost"
          label="Connection lost"
          detail={
            canConnect
              ? `${view.run ? "The work goes on. " : ""}AiDEX connects again by itself.`
              : "AiDEX connects again once AiDEX Core runs."
          }
          actions={
            canConnect ? (
              <Button size="sm" variant="outline" icon={<RefreshIcon />} disabled={isBusy} onClick={onFollow}>
                Connect now
              </Button>
            ) : undefined
          }
        />
      );
  }
}
