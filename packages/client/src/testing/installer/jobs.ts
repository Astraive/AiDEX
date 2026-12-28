// Installs that get a little further each time the page asks how far they are.
import type {
  InstallJob,
  InstallJobErrorCode,
  InstallTarget,
  SetupErrorPayload,
} from "../../dto/installer";
import { reject } from "../handlers";
import { jobError, jobErrors, setupError } from "./errors";
import type { InstallerOptions } from "./options";
import type { Packages } from "./packages";
import { installed, type Place, type Targets } from "./targets";

type Frame = readonly [InstallJob["phase"], share: number];

const copying: readonly Frame[] = [
  ["check", 0],
  ["copy", 0],
  ["copy", 0.18],
  ["copy", 0.34],
  ["verify", 0.5],
  ["verify", 0.81],
  ["test", 1],
  ["activate", 1],
];
/** The version that is there already is read first, and copied again only if it is damaged. */
const comparing: readonly Frame[] = [
  ["check", 0],
  ["check", 0.4],
];

const OTHER_BUILD =
  "Another build of this version is installed already. It is not damaged, so nothing was replaced.";

type Course = NonNullable<InstallerOptions["job"]>;
const fails = (course: Course): course is InstallJobErrorCode => course in jobErrors;

type Running = {
  job: InstallJob;
  place: Place;
  frames: readonly Frame[];
  frame: number;
  /** Where the job waits or fails, if it is to do that. */
  middle: number;
  /** What the install needs, for a drive that has no room for it. */
  space: { required_bytes: number; available_bytes: number | null };
  /** The package is another build of the version that is there and intact. */
  notNewer: boolean;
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

  function fail(job: InstallJob, code: InstallJobErrorCode, data: Partial<SetupErrorPayload["data"]>, says?: string) {
    const { message, data: all } = jobError(code, data, says);
    job.state = "failed";
    job.error = { code, reason: code, message, ...all };
  }

  function advance(run: Running) {
    const { job, frames } = run;
    const last = run.frame === frames.length - 1;
    if (job.state !== "running") return;
    if (run.cancelled) {
      job.state = "cancelled";
      return;
    }
    if (course === "waits" && run.frame === run.middle) return;
    if (course === "activates" && last) return;
    if (run.frame === run.middle && fails(course)) {
      run.place.unplugged = course === "drive_removed";
      // The version that is there needs room for another copy only then.
      job.damaged = frames === comparing && course === "low_space";
      return fail(job, course, {
        detail: "app/staging/upd_01/runtime/omp/omp.exe: the device is not ready (os error 21)",
        ...(course === "low_space" ? run.space : {}),
      });
    }
    if (last && run.notNewer) return fail(job, "not_newer", {}, OTHER_BUILD);
    if (last) {
      job.state = "completed";
      job.report = run.complete();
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
      const same = plan.action === "up_to_date";
      const { version } = plan.details;
      started += 1;
      current = {
        place,
        frames: same ? comparing : copying,
        frame: 0,
        middle: same ? 1 : 3,
        space: { required_bytes: plan.details.required_bytes, available_bytes: plan.free_bytes },
        notNewer: plan.other_build,
        cancelled: false,
        job: {
          id: `install_${started}`,
          drive_root: place.root,
          started_at: "2026-12-24T10:00:00.000Z",
          state: "running",
          phase: "check",
          bytes_done: 0,
          // Copying, reading the copy back, and checking it.
          bytes_total: plan.details.installed_bytes * 2,
          damaged: false,
          report: null,
          error: null,
        },
        complete() {
          const before = place.installation?.version ?? null;
          const previous = plan.action === "upgrade" ? before : null;
          if (!same) installed(place, plan.build, version, previous);
          return {
            action: plan.action,
            version,
            dir: `versions/${version}-windows-x64`,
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
