"use client";

import { useEffect, useRef, useState, type FormEvent } from "react";
import { SetupFooter, SetupWindow, StepTrack } from "@aidex/ui/installer";
import { ArrowLeftIcon, ArrowRightIcon } from "@aidex/ui/icons";
import { Button, Stack } from "@aidex/ui/primitives";
import { isEligibleVolume } from "@aidex/client/dto/drive";
import type { InstallTarget } from "@aidex/client/dto/installer";
import { checkInstall, inspectTarget, listDrives } from "@aidex/client/installer";
import { stepIndex, steps, type StepId } from "./lib/steps";
import { DEFAULT_INSTALL_MODE, type InstallMode } from "./lib/target";
import { useInstall } from "./lib/useInstall";
import { usePackage } from "./lib/usePackage";
import { useQuery } from "./lib/useQuery";
import { useSystemTheme } from "./lib/useSystemTheme";
import { InstallStep } from "./steps/install/InstallStep";
import { isNotNeeded } from "./steps/install/Stopped";
import { useLaunch } from "./steps/install/useLaunch";
import { TargetStep } from "./steps/location/TargetStep";
import { PackageStep } from "./steps/package/PackageStep";
import { installVerb, ReviewStep } from "./steps/review/ReviewStep";

const FORM_ID = "setup-step";
const NOTE_ID = "setup-note";

/** AiDEX Setup: choose a place and a signed package, check both, and install. */
export default function App() {
  useSystemTheme();
  const [step, setStep] = useState<StepId>("target");
  const [mode, setMode] = useState<InstallMode>(DEFAULT_INSTALL_MODE);
  const [driveRoot, setDriveRoot] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const { run, start, cancel, reset } = useInstall();
  const launch = useLaunch();

  const drives = useQuery("drives", listDrives);
  // A drive that is not there any more is not chosen any more.
  const drive = drives.data?.find((volume) => volume.root === driveRoot)?.root ?? null;
  // Another drive that gets its letter later is a new choice.
  const gone = drives.data !== null && driveRoot !== null && drive === null;
  useEffect(() => {
    if (gone) setDriveRoot(null);
  }, [gone]);
  const target: InstallTarget | null =
    mode === "standard" ? { mode } : drive === null ? null : { mode, root: drive };
  const targetKey = target && JSON.stringify(target);
  const inspection = useQuery(targetKey, () => inspectTarget(target!));
  const choice = usePackage();
  const path = choice.report?.details ? choice.report.path : null;
  // An install that is on, or just ended, has the window for itself. A review needs its subjects.
  const missing: StepId | null = !target ? "target" : !path ? "package" : null;
  const shown: StepId =
    run.phase !== "idle" ? "install" : step === "review" && missing ? missing : step;
  const planKey = shown === "review" ? JSON.stringify([target, path]) : null;
  const plan = useQuery(planKey, () => checkInstall(target!, path!));

  const titleRef = useRef<HTMLHeadingElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  // A new view starts at its top, with the focus on its heading.
  const view = `${shown}:${run.phase === "starting" ? "running" : run.phase}`;
  const lastView = useRef(view);
  useEffect(() => {
    if (lastView.current === view) return;
    lastView.current = view;
    contentRef.current?.scrollTo({ top: 0 });
    titleRef.current?.focus({ preventScroll: true });
  }, [view]);

  const over = run.phase === "finished" || run.phase === "cancelled" || run.phase === "failed";
  const reloadInspection = inspection.reload;
  const reloadDrives = drives.reload;
  const refresh = () => {
    reloadDrives();
    reloadInspection();
  };
  // Whatever happened, what is at the target now is not what it was.
  useEffect(() => {
    if (over) reloadInspection();
  }, [over, reloadInspection]);

  // A window that was loaded again during an install knows only the job.
  const jobRoot = run.phase === "running" || run.phase === "finished" ? run.job.drive_root : null;
  useEffect(() => {
    if (jobRoot === null || target || !drives.data) return;
    if (drives.data.some((volume) => volume.root === jobRoot)) setDriveRoot(jobRoot);
    else setMode("standard");
  }, [jobRoot, target, drives.data]);

  const goTo = (next: StepId) => {
    setProblem(null);
    setStep(next);
  };

  const blocked = (): string | null => {
    if (shown === "target") {
      if (!target) return drives.loading ? "Setup is still looking for drives." : "Choose a drive first.";
      if (inspection.loading) return "Setup is still looking at this place.";
      if (!inspection.data) return "Setup cannot use a place that it cannot read.";
      if (!inspection.data.eligible || inspection.data.health_error) return "Choose another place.";
    }
    if (shown === "package" && !path)
      return choice.report ? "Choose a package that Setup can install." : "Choose a package file first.";
    return null;
  };

  /** The place that is chosen, in the part of the window that never scrolls away. */
  const targetNote = (): string | null => {
    if (!target && drives.loading) return "Looking for drives…";
    if (!target && drives.data && !drives.data.some(isEligibleVolume)) return "Setup found no USB drive.";
    if (inspection.loading) return "Looking at this place…";
    if (!inspection.data) return null;
    const { eligible, health_error, installation } = inspection.data;
    if (!eligible || health_error) return "AiDEX cannot be installed there.";
    if (installation?.unfinished) return "An earlier installation there did not finish.";
    return installation?.version ? `AiDEX ${installation.version} is installed there.` : null;
  };

  const ready = Boolean(plan.data?.action) && !plan.data?.problems.length && !plan.loading;
  const install = () => {
    if (!target || !path) return;
    launch.reset();
    start(target, path);
  };

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (shown === "review") {
      if (ready) install();
      return;
    }
    const reason = blocked();
    setProblem(reason);
    if (!reason && shown !== "install") goTo(steps[stepIndex(shown) + 1].id);
  };

  /** Back to where another install starts, with what is true now. */
  const leave = (next: StepId) => {
    reset();
    launch.reset();
    refresh();
    goTo(next);
  };

  const current = stepIndex(shown);
  const track = steps.map((entry, index) => ({
    id: entry.id,
    title: entry.title,
    status:
      index < current || run.phase === "finished"
        ? ("complete" as const)
        : index === current
          ? ("current" as const)
          : ("upcoming" as const),
    reachable: index < current && run.phase === "idle",
  }));

  return (
    <SetupWindow
      title="AiDEX Setup"
      contentRef={contentRef}
      steps={<StepTrack label="Installation steps" steps={track} onSelect={(id) => goTo(id as StepId)} />}
      footer={footer()}
    >
      <form id={FORM_ID} onSubmit={submit} noValidate>
        <Stack gap={7}>{body()}</Stack>
      </form>
    </SetupWindow>
  );

  function body() {
    switch (shown) {
      case "target":
        return (
          <TargetStep
            mode={mode}
            onModeChange={(next) => {
              setProblem(null);
              setMode(next);
            }}
            driveRoot={drive}
            onDriveChange={(root) => {
              setProblem(null);
              setDriveRoot(root);
            }}
            drives={drives}
            inspection={inspection}
            onRefresh={() => {
              setProblem(null);
              refresh();
            }}
            titleRef={titleRef}
          />
        );
      case "package":
        return (
          <PackageStep
            choice={choice}
            onChoose={() => {
              setProblem(null);
              void choice.choose();
            }}
            titleRef={titleRef}
          />
        );
      case "review":
        return <ReviewStep mode={mode} plan={plan} onChange={goTo} titleRef={titleRef} />;
      case "install":
        return (
          <InstallStep mode={mode} run={run} inspection={inspection} launch={launch} titleRef={titleRef} />
        );
    }
  }

  function footer() {
    switch (run.phase) {
      case "starting":
        return (
          <SetupFooter noteId={NOTE_ID} note="Preparing the installation…">
            {null}
          </SetupFooter>
        );
      case "running": {
        const { job, stop } = run;
        return (
          <SetupFooter
            noteId={NOTE_ID}
            note={stop === "stopping" ? "Stopping and cleaning up…" : "You can cancel until AiDEX switches to the new version."}
          >
            <Button
              variant="outline"
              onClick={() => void cancel(job.id)}
              disabled={stop !== "none" || job.phase === "activate"}
              focusableWhenDisabled
            >
              Cancel
            </Button>
          </SetupFooter>
        );
      }
      case "finished": {
        const { id } = run.job;
        const canOpen = inspection.data?.installation?.desktop ?? false;
        return (
          <SetupFooter noteId={NOTE_ID} note={launch.state === "opening" ? "Opening AiDEX…" : null}>
            <Button variant="outline" onClick={() => leave("target")}>
              Install somewhere else
            </Button>
            {canOpen ? (
              <Button
                variant="primary"
                onClick={() => void launch.open(id)}
                disabled={launch.state !== "closed"}
                focusableWhenDisabled
              >
                Open AiDEX
              </Button>
            ) : null}
          </SetupFooter>
        );
      }
      case "cancelled":
      case "failed":
        return (
          <SetupFooter noteId={NOTE_ID} note={null}>
            <Button variant="outline" icon={<ArrowLeftIcon />} onClick={() => leave("review")}>
              Back to review
            </Button>
            {isNotNeeded(run) ? (
              // Its key keeps it apart from Continue, which would take its place and the same click.
              <Button key="another" variant="primary" onClick={() => leave("package")}>
                Choose another package
              </Button>
            ) : (
              <Button variant="primary" onClick={install} disabled={!target || !path}>
                {run.phase === "cancelled" ? "Install again" : "Try again"}
              </Button>
            )}
          </SetupFooter>
        );
    }
    const back = current > 0 && (
      <Button variant="outline" icon={<ArrowLeftIcon />} onClick={() => goTo(steps[current - 1].id)}>
        Back
      </Button>
    );
    if (shown === "review")
      return (
        <SetupFooter
          noteId={NOTE_ID}
          note={ready ? null : plan.loading ? "Checking…" : "Solve the problem above to go on."}
        >
          {back}
          <Button type="submit" form={FORM_ID} variant="primary" disabled={!ready} aria-describedby={NOTE_ID}>
            {plan.data ? installVerb(plan.data) : "Install"}
          </Button>
        </SetupFooter>
      );
    return (
      <SetupFooter
        noteId={NOTE_ID}
        note={problem ?? (shown === "target" ? targetNote() : null)}
        noteTone={problem ? "danger" : "neutral"}
      >
        {back}
        <Button type="submit" form={FORM_ID} variant="primary" trailing={<ArrowRightIcon />}>
          Continue
        </Button>
      </SetupFooter>
    );
  }
}
