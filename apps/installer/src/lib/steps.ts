/** The setup steps in order; `title` is what the step track shows. */
export const steps = [
  { id: "target", title: "Location" },
  { id: "package", title: "Package" },
  { id: "review", title: "Review" },
  { id: "install", title: "Install" },
] as const;

export type StepId = (typeof steps)[number]["id"];

export const stepIndex = (id: StepId): number => steps.findIndex((step) => step.id === id);

/** The line above a step's heading. */
export const stepLabel = (id: StepId): string => `Step ${stepIndex(id) + 1} of ${steps.length}`;
