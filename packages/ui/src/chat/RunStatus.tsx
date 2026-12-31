import { cn } from "cn";
import type { ReactNode, Ref } from "react";
import { EyeOffIcon, LoaderIcon, PlugIcon, ShieldIcon } from "../icons";

/**
 * - `working`: the agent works and what it does shows as it happens.
 * - `waiting`: it goes on once the reader answers.
 * - `away`: it goes on, but what it does is not shown here.
 * - `lost`: the connection to it is gone.
 */
export type RunState = "working" | "waiting" | "away" | "lost";

export type RunStatusProps = {
  state: RunState;
  /** What is going on, e.g. "Working". Screen readers hear it when it changes. */
  label: string;
  /** What the label does not say, e.g. "The work goes on." */
  detail?: string;
  /**
   * How long it has been going on, e.g. "1m 05s". Not read out, because it changes all the time. A component
   * that keeps the time itself draws only the time anew.
   */
  elapsed?: ReactNode;
  /** What can be done about it, such as a Stop button. */
  actions?: ReactNode;
  /**
   * The line itself, which takes focus without being a tab stop. It is where the focus can wait while the agent
   * works: no key does anything there, and Tab goes on to the first of `actions`.
   */
  ref?: Ref<HTMLDivElement>;
};

const LOOK: Record<RunState, { icon: ReactNode; box: string; tone: string }> = {
  working: {
    icon: <LoaderIcon className="animate-spin motion-reduce:animate-none" />,
    box: "border-transparent",
    tone: "text-info",
  },
  waiting: { icon: <ShieldIcon />, box: "border-transparent", tone: "text-warning" },
  away: { icon: <EyeOffIcon />, box: "border-dashed bg-card", tone: "text-muted-foreground" },
  lost: { icon: <PlugIcon />, box: "border-warning/40 bg-card", tone: "text-warning" },
};

/** One line above the composer that says what the agent is doing, with the controls for it. */
export function RunStatus({ state, label, detail, elapsed, actions, ref }: RunStatusProps) {
  const { icon, box, tone } = LOOK[state];
  return (
    <div
      ref={ref}
      role="group"
      tabIndex={-1}
      aria-label="Status"
      data-slot="run-status"
      data-state={state}
      className={cn("flex min-h-(--aidex-row-md) min-w-0 flex-wrap items-center gap-x-2 gap-y-1 rounded-xl border px-4 py-1 text-sm", box)}
    >
      <span aria-hidden="true" className={cn("shrink-0 [&_svg]:size-4", tone)}>
        {icon}
      </span>
      <p className="flex min-w-0 flex-1 basis-60 flex-wrap items-baseline gap-x-2">
        <span role="status" className="min-w-0 wrap-anywhere">
          <span className="font-medium text-foreground">{label}</span>
          {detail ? <span className="text-muted-foreground"> {detail}</span> : null}
        </span>
        {elapsed ? <span className="shrink-0 text-xs text-muted-foreground tabular-nums">{elapsed}</span> : null}
      </p>
      {actions ? <div className="flex shrink-0 items-center gap-1">{actions}</div> : null}
    </div>
  );
}
