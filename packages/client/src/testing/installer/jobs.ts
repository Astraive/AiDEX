// Installs that get a little further each time the page asks how far they are.
import type { InstallJob, InstallJobErrorCode, InstallTarget } from "../../dto/installer";
import { reject } from "../handlers";
import { jobError, jobErrors, setupError } from "./errors";
import type { InstallerOptions } from "./options";
import type { Packages } from "./packages";
import { installed, type Place, type Targets } from "./targets";

type Frame = readonly [InstallJob["phase"], share: number];

const frames: readonly Frame[] = [
  ["check", 0],
  ["copy", 0],
  ["copy", 0.18],
  ["copy", 0.34],
  ["verify", 0.5],
  ["verify", 0.81],
  ["test", 1],
  ["activate", 1],
];
/** The middle of the copy, where a job waits or fails. */
const MIDDLE = 3;

type Course = NonNullable<InstallerOptions["job"]>;
const fails = (course: Course): course is InstallJobErrorCode => course in jobErrors;

type Running = {
  job: InstallJob;
  place: Place;
  frame: number;
  cancelled: boolean;
  complete: () => NonNullable<InstallJob["report"]>;
};

export function createJobs(
  { job: course = "completes", launches = true }: InstallerOptions,
  targets: Targets,
  packages: Packages,
) {
  let current: Running | null = null;
  let started = 0;

  const known = (id: string): Running =>
    current?.job.id === id
      ? current
      : reject(setupError("not_found", "unknown_install", "Setup does not know this installation."));

  const isRunning = (run: Running | null): run is Running => run?.job.state === "running";

  function advance(run: Running) {
    const { job } = run;
    if (job.state !== "running") return;
    if (run.cancelled) {
      job.state = "cancelled";
      return;
    }
    if (course === "waits" && run.frame === MIDDLE) return;
    if (course === "activates" && run.frame === frames.length - 1) return;
    if (run.frame === frames.length - 1) {
      job.state = "completed";
      job.report = run.complete();
      return;
    }
    if (run.frame === MIDDLE && fails(course)) {
      const { message, data } = jobError(course, {
        detail: "app/staging/upd_01/runtime/omp/omp.exe: the device is not ready (os error 21)",
      });
      job.state = "failed";
      job.error = { code: course, reason: course, message, ...data };
      return;
    }
    run.frame += 1;
    const [phase, share] = frames[run.frame];
    job.phase = phase;
    job.bytes_done = Math.round(job.bytes_total * share);
  }

  return {
    start(target: InstallTarget, path: string): InstallJob {
      if (isRunning(current)) reject(jobError("busy"));
      const plan = packages.require(target, path);
      const place = targets.find(target);
      started += 1;
      current = {
        place,
        frame: 0,
        cancelled: false,
        job: {
          id: `install_${started}`,
          drive_root: place.root,
          started_at: "2026-12-24T10:00:00.000Z",
          state: "running",
          phase: "check",
          bytes_done: 0,
          // Copying, reading the copy back, and checking it.
          bytes_total: plan.bytes * 2,
          report: null,
          error: null,
        },
        complete() {
          const before = place.installation?.version ?? null;
          const previous = plan.action === "upgrade" ? before : null;
          if (plan.action !== "up_to_date") installed(place, plan.version, previous);
          return {
            action: plan.action,
            version: plan.version,
            dir: `versions/${plan.version}-windows-x64`,
            previous,
            warnings: [],
          };
        },
      };
      return current.job;
    },
    status(id: string): InstallJob {
      const run = known(id);
      advance(run);
      return run.job;
    },
    current: () => (isRunning(current) ? current.job : null),
    cancel(id: string): boolean {
      const run = known(id);
      if (!isRunning(run) || run.job.phase === "activate") return false;
      run.cancelled = true;
      return true;
    },
    launch(id: string): null {
      const { job, place } = known(id);
      if (job.state !== "completed")
        reject(setupError("conflict", "not_installed", "AiDEX is not installed yet."));
      if (!launches)
        reject(
          setupError(
            "unavailable",
            "launch_failed",
            `AiDEX did not start. You can try to open ${place.installation?.launcher} yourself.`,
            { detail: "exit code: 3: the display could not be opened" },
          ),
        );
      return null;
    },
  };
}
