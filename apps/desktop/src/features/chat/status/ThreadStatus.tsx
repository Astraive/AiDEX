import type { ReactNode, Ref } from "react";
import { RunStatus, formatDuration, type RunStatusProps } from "@aidex/ui/chat";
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
  /** The line, and Stop in it while there is a run to stop. */
  statusRef: Ref<HTMLDivElement>;
  stopRef: Ref<HTMLButtonElement>;
  /** Ends the work. */
  onStop: () => void;
  /** Leaves the work going, and shows no more of it. */
  onLeave: () => void;
  /** Shows it again: what happened meanwhile, and what happens now. */
  onFollow: () => void;
};

/** How long a run has been going on. Its own component, so that only the clock is drawn each second. */
function Elapsed({ since }: { since: number }) {
  return formatDuration(Math.max(0, useNow(1000) - since));
}

type Line = Omit<RunStatusProps, "actions"> & {
  /** The first button: Stop following, or how to see the work again. */
  first?: { label: string; icon: ReactNode; isQuiet?: boolean; onClick: () => void };
  /** There is work to stop. */
  canStop?: boolean;
};

function lineOf({ view, canConnect, onLeave, onFollow }: Props): Line | null {
  const followed = { first: { label: "Stop following", icon: <EyeOffIcon />, isQuiet: true, onClick: onLeave }, canStop: true };
  switch (view.state) {
    case "idle":
      return null;
    case "sending":
      return { state: "working", label: "Sending" };
    case "working":
      return { ...followed, state: "working", label: "Working", elapsed: <Elapsed since={view.run.created_at} /> };
    case "waiting": {
      const label = view.waiting > 1 ? `Waiting for ${view.waiting} answers` : "Waiting for your answer";
      return { ...followed, state: "waiting", label, detail: "The work goes on after that." };
    }
    case "away":
      return {
        state: "away",
        label: "Not following",
        detail: "The work goes on, but new steps do not show here.",
        first: { label: "Follow again", icon: <EyeIcon />, onClick: onFollow },
        canStop: true,
      };
    case "lost":
      return canConnect
        ? {
            state: "lost",
            label: "Connection lost",
            detail: `${view.run ? "The work goes on. " : ""}AiDEX connects again by itself.`,
            first: { label: "Connect now", icon: <RefreshIcon />, onClick: onFollow },
          }
        : { state: "lost", label: "Connection lost", detail: "AiDEX connects again once AiDEX Core runs." };
  }
}

/**
 * One line over the composer: what the thread is doing, and Stop, Stop following, or how to see it again. The
 * buttons are the same ones whatever the line says, so that the focus stays on the one that has it.
 */
export function ThreadStatus(props: Props) {
  const line = lineOf(props);
  if (!line) return null;
  const { first, canStop, ...status } = line;
  const actions = (
    <>
      {first ? (
        <Button
          size="sm"
          variant={first.isQuiet ? "ghost" : "outline"}
          icon={first.icon}
          disabled={props.isBusy}
          focusableWhenDisabled
          onClick={first.onClick}
        >
          {first.label}
        </Button>
      ) : null}
      {canStop ? (
        <Button
          ref={props.stopRef}
          size="sm"
          variant="outline"
          icon={<StopIcon />}
          disabled={props.isBusy}
          focusableWhenDisabled
          onClick={props.onStop}
        >
          Stop
        </Button>
      ) : null}
    </>
  );
  return <RunStatus ref={props.statusRef} {...status} actions={first || canStop ? actions : undefined} />;
}
