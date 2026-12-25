import { useCallback, useEffect, useRef, useState } from "react";
import type { InstallJob, InstallTarget } from "@aidex/client/dto/installer";
import { AidexError, toAidexError } from "@aidex/client/errors";
import { cancelInstall, currentInstall, installStatus, startInstall } from "@aidex/client/installer";

const POLL_MS = 250;

export type InstallRun =
  | { phase: "idle" }
  | { phase: "starting" }
  /** `stopping` after a cancel; `late` if it came when the new version was being activated already. */
  | { phase: "running"; job: InstallJob; stop: "none" | "stopping" | "late" }
  | { phase: "finished"; job: InstallJob }
  /** `damaged` if the version that is still installed is. */
  | { phase: "cancelled"; damaged: boolean }
  | { phase: "failed"; error: AidexError; damaged: boolean };

function ended(job: InstallJob): InstallRun {
  if (job.state === "completed") return { phase: "finished", job };
  const { damaged } = job;
  if (job.state === "cancelled") return { phase: "cancelled", damaged };
  const { code, message, ...data } = job.error ?? {
    code: "failed",
    message: "The installation was interrupted.",
  };
  return { phase: "failed", error: new AidexError({ code: "internal", kind: code, message, data }), damaged };
}

/** Runs an install in Setup's own process and follows it to its end. */
export function useInstall() {
  const [run, setRun] = useState<InstallRun>({ phase: "idle" });
  // Only the last start or reset may still change what is shown.
  const turn = useRef(0);

  const follow = useCallback(async (first: InstallJob, mine: number) => {
    const live = () => turn.current === mine;
    let job = first;
    while (live() && job.state === "running") {
      const shown = job;
      setRun((current) => ({
        phase: "running",
        job: shown,
        stop: current.phase === "running" ? current.stop : "none",
      }));
      await new Promise((resolve) => setTimeout(resolve, POLL_MS));
      job = await installStatus(job.id);
    }
    if (live()) setRun(ended(job));
  }, []);

  const begin = useCallback(
    async (load: () => Promise<InstallJob | null>) => {
      const mine = ++turn.current;
      try {
        const job = await load();
        if (job && turn.current === mine) await follow(job, mine);
      } catch (caught) {
        if (turn.current === mine) setRun({ phase: "failed", error: toAidexError(caught), damaged: false });
      }
    },
    [follow],
  );

  // A window that was loaded again goes on showing the install that is still running.
  useEffect(() => {
    void begin(() => currentInstall().catch(() => null));
    return () => {
      turn.current += 1;
    };
  }, [begin]);

  const start = useCallback(
    (target: InstallTarget, path: string) => {
      setRun({ phase: "starting" });
      void begin(() => startInstall(target, path));
    },
    [begin],
  );

  const cancel = useCallback(async (id: string) => {
    const stop = (state: "none" | "stopping" | "late") =>
      setRun((current) => (current.phase === "running" ? { ...current, stop: state } : current));
    stop("stopping");
    try {
      if (!(await cancelInstall(id))) stop("late");
    } catch {
      // Setup itself did not answer; the button can be pressed again.
      stop("none");
    }
  }, []);

  const reset = useCallback(() => {
    turn.current += 1;
    setRun({ phase: "idle" });
  }, []);

  return { run, start, cancel, reset };
}
