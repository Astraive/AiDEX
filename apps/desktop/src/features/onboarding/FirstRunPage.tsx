import { useEffect, useRef, useState } from "react";
import { Brand, StepList, type Step } from "@aidex/ui/components";
import { FocusLayout } from "@aidex/ui/desktop";
import { Button, Card, Container, Heading, Stack, Text } from "@aidex/ui/primitives";
import { useThreads } from "../../app/providers/threads";
import { useRpc } from "../../hooks/useRpc";
import { ErrorKind } from "@aidex/client/errors";
import { vaultHeadline } from "../home/readiness";
import { useModels } from "../home/useReadiness";
import { openUnlockScreen } from "../../lib/unlockScreen";
import { useProviderCatalog } from "../model-manager/catalog/ProviderCatalog";
import { CoreStatusNotice } from "../system/CoreStatusNotice";
import { LockedNotice } from "../system/LockedNotice";
import { ompVersionText } from "../model-manager/catalog/omp";
import { AgentStep } from "./AgentStep";
import { ModelStep } from "./ModelStep";
import { ProjectStep } from "./ProjectStep";
import { skippedSteps, skipStep } from "./progress";
import { currentStep, SETUP_STEPS, stepLabel, type GuideStepId, type StepId } from "./steps";
import { ThreadStep } from "./ThreadStep";

const VAULT_COPY = {
  locked: { title: "Unlock your drive", lead: "Setup goes on once it is open." },
  missing: { title: "Create your passphrase", lead: "It encrypts the keys and threads AiDEX keeps on this drive." },
  unavailable: { title: "Your drive's vault cannot be used", lead: "AiDEX cannot open it." },
};

type Props = {
  drive: string;
  hasThread: boolean;
  /** Leave the guide for the workspace. */
  onClose: () => void;
  /** The first message was handed over; `page` is where its thread starts. */
  onStarted: (page: "chat" | "agent") => void;
};

const COPY: Record<GuideStepId, { title: string; lead: string }> = {
  agent: {
    title: "Check Oh My Pi",
    lead: "The agent that comes with AiDEX works inside your projects.",
  },
  model: {
    title: "Add a model",
    lead: "Use a provider key, or run a model on this computer.",
  },
  project: {
    title: "Open a project",
    lead: "The folder your agent works in.",
  },
  thread: {
    title: "Start your first thread",
    lead: "Say what you want done. You can change the model and project here.",
  },
};

export function FirstRunPage({ drive, hasThread, onClose, onStarted }: Props) {
  const catalog = useProviderCatalog();
  const { projects } = useThreads();
  const models = useModels();
  // Read again whenever the vault locks, also from outside the app.
  const vault = useRpc("vault.status");
  const state = vault.data?.state;
  // Every step after the passphrase saves something in the vault.
  const blocked = state === "locked" || state === "missing" || state === "unavailable" ? state : null;
  // A daemon without a vault service asks for no passphrase.
  const unlocked = state === "unlocked" || vault.error?.kind === ErrorKind.methodNotFound;
  const [skipped, setSkipped] = useState(() => skippedSteps(sessionStorage, drive));

  const own = catalog.runtimes.filter(({ driver }) => driver === "omp");
  const agent = own.find(({ enabled }) => enabled) ?? own[0];
  const health = agent ? catalog.runtimeHealth[agent.id] : undefined;
  const agentReady = catalog.runtimesError
    ? false
    : !catalog.read.runtimes
      ? undefined
      : !agent?.enabled
        ? false
        : health?.state === "ready"
          ? health.health.installed && health.health.protocol_ready
          : health?.state === "error"
            ? false
            : undefined;
  const facts = {
    agent: agentReady,
    model: models.loading ? undefined : models.usable,
    project: projects.items ? projects.items.length > 0 : projects.error ? false : undefined,
    hasThread,
  };
  const [holding, setHolding] = useState(false);
  const current = holding ? "model" : currentStep(facts, skipped);
  // While a step is read again, the one on screen stays.
  const last = useRef<GuideStepId | null>(null);
  if (current !== "checking" && current !== "finished") last.current = current;
  const step = current === "checking" || current === "finished" ? last.current : current;

  useEffect(() => {
    if (current === "finished") onClose();
  }, [current, onClose]);
  const shown: StepId | null = blocked ? "passphrase" : step;
  const copy = blocked ? VAULT_COPY[blocked] : step ? COPY[step] : null;
  const headingRef = useRef<HTMLHeadingElement>(null);
  useEffect(() => headingRef.current?.focus(), [shown]);

  const done: Record<StepId, boolean> = {
    drive: true,
    passphrase: unlocked,
    agent: facts.agent === true,
    model: facts.model === true,
    project: facts.project === true,
    thread: hasThread,
  };
  const detail: Partial<Record<StepId, string>> = {
    agent: health?.state === "ready" && done.agent ? `Version ${ompVersionText(health.health)}` : undefined,
  };
  const steps: Step[] = SETUP_STEPS.map(({ id, title }) => ({
    title,
    status: id === shown ? "active" : done[id] ? "done" : "pending",
    description: detail[id] ?? (!done[id] && id !== shown && (skipped as ReadonlySet<StepId>).has(id) ? "Skipped for now" : undefined),
  }));

  const skip = () => {
    if (!step || step === "thread") return;
    skipStep(sessionStorage, drive, step);
    setSkipped(skippedSteps(sessionStorage, drive));
  };

  return (
    <FocusLayout>
      <Container size="sm" verticallyCentered>
        <Stack gap={6}>
          <Stack gap={3} align="center">
            <Brand size="lg" />
            {shown && copy ? (
              <>
                <Text tone="muted" align="center">
                  {stepLabel(shown)}
                </Text>
                <Heading ref={headingRef} tabIndex={-1} level={1} size="title" align="center">
                  {copy.title}
                </Heading>
                <Text tone="secondary" align="center">
                  {copy.lead}
                </Text>
              </>
            ) : (
              <Text tone="secondary" role="status">
                Checking your setup…
              </Text>
            )}
          </Stack>
          <CoreStatusNotice requires="daemon" />
          {blocked === "locked" ? (
            <LockedNotice>The drive is locked. Unlock it to go on with setup.</LockedNotice>
          ) : blocked ? (
            <Card>
              <Stack gap={4}>
                <Text>{vaultHeadline(blocked)}, so nothing can be set up on it.</Text>
                <Button variant="primary" size="lg" align="center" fullWidth onClick={openUnlockScreen}>
                  {blocked === "missing" ? "Create a passphrase" : "See what is wrong"}
                </Button>
              </Stack>
            </Card>
          ) : null}
          {step && !blocked ? (
            <Card>
              {step === "agent" ? (
                <AgentStep runtime={agent} />
              ) : step === "model" ? (
                <ModelStep problems={models.problems} unlisted={models.unlisted} onDialog={setHolding} />
              ) : step === "project" ? (
                <ProjectStep />
              ) : (
                <ThreadStep onStarted={onStarted} />
              )}
            </Card>
          ) : null}
          <Stack direction="row" gap={2} justify="center" wrap>
            {step && !blocked && step !== "thread" ? (
              <Button variant="ghost" onClick={skip}>
                Skip this step
              </Button>
            ) : null}
            <Button variant="ghost" onClick={onClose}>
              Skip setup
            </Button>
          </Stack>
          <Card>
            <StepList aria-label="Setup steps" steps={steps} />
          </Card>
        </Stack>
      </Container>
    </FocusLayout>
  );
}
