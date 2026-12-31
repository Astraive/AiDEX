// The first run as one path, and which step of it is current. Every step is judged by what the drive
// really holds, so leaving at any point and coming back resumes at the right place.

/** In order. The first two are the launch screens; the rest are the guide in the workspace. */
export const SETUP_STEPS = [
  { id: "drive", title: "Drive" },
  { id: "passphrase", title: "Passphrase" },
  { id: "agent", title: "Oh My Pi" },
  { id: "model", title: "Model" },
  { id: "project", title: "Project" },
  { id: "thread", title: "First thread" },
] as const;

export type StepId = (typeof SETUP_STEPS)[number]["id"];
/** The steps the guide shows; the thread ends it, so only a thread can finish the last one. */
export type GuideStepId = Exclude<StepId, "drive" | "passphrase">;
export type SkippableStepId = Exclude<GuideStepId, "thread">;

/** `undefined` while it is still being read. */
export type SetupFacts = Record<SkippableStepId, boolean | undefined> & { hasThread: boolean };

export const stepNumber = (id: StepId): number => SETUP_STEPS.findIndex((step) => step.id === id) + 1;

export const stepLabel = (id: StepId): string => `Step ${stepNumber(id)} of ${SETUP_STEPS.length}`;

/**
 * The step to show: the first that is neither done nor skipped. `"checking"` while the facts of an
 * earlier step are not read yet, and `"finished"` once the drive has a thread and nothing is missing.
 */
export function currentStep(
  facts: SetupFacts,
  skipped: ReadonlySet<SkippableStepId>,
): GuideStepId | "checking" | "finished" {
  for (const id of ["agent", "model", "project"] as const) {
    if (skipped.has(id)) continue;
    if (facts[id] === undefined) return "checking";
    if (!facts[id]) return id;
  }
  return facts.hasThread ? "finished" : "thread";
}
