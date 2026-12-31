import { EmptyState, List, ListRow, SectionHeader } from "@aidex/ui/components";
import { ChatIcon, FolderIcon, KeyIcon, PlusIcon } from "@aidex/ui/icons";
import { Button, Heading, Stack, StatusIndicator, Text } from "@aidex/ui/primitives";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { useNow } from "../../hooks/useNow";
import { useRpc } from "../../hooks/useRpc";
import { lastActivity, threadRoute, threadState, threadTitle } from "../../lib/threads";
import { openUnlockScreen } from "../../lib/unlockScreen";
import { useProviderCatalog } from "../model-manager/catalog/ProviderCatalog";
import { providerSelectionId } from "../model-manager/providers/selection";
import { useFirstRun } from "../onboarding/FirstRunContext";
import { keyHeadline, unlistedHeadline, vaultHeadline, type Readiness, type Unlisted } from "./readiness";

const SHOWN = 4;

/** The dot beside what a thread is doing; the words say it, the color only helps to find it. */
const TONES = { attention: "warning", failed: "danger", finished: "success" } as const;

type Props = {
  ready: Readiness;
  /** The project a new thread starts in; `""` for none. */
  projectId: string;
  onPickProject: (id: string) => void;
};

/**
 * The start screen above the composer: what is missing before a thread can be answered, or else the
 * latest threads and projects. The composer below it chooses the model, the mode and the project.
 */
export function HomeStart({ ready, projectId, onPickProject }: Props) {
  return (
    <Stack gap={6}>
      <Start ready={ready} />
      <ContinueSetup />
      <RecentThreads />
      <Projects selected={projectId} onPick={onPickProject} />
    </Stack>
  );
}

/** Leads back into the guide for as long as the drive has no thread, however it was left. */
function ContinueSetup() {
  const { reopen } = useFirstRun();
  // Every thread, archived ones included.
  if (useRpc("conversation.list", { limit: 1 }).data?.total_sessions !== 0) return null;
  return (
    <Stack direction="row" justify="center">
      <Button variant="outline" onClick={reopen}>
        Continue setup
      </Button>
    </Stack>
  );
}

const UNLISTED_HINTS: Record<Unlisted["reason"], string> = {
  offline: "Turn the network back on, or use a local model.",
  failed: "Check your connection and the provider settings, or choose another model.",
  empty: "Check the provider settings, or add another model.",
};

function Start({ ready }: { ready: Readiness }) {
  const { navigate } = useNavigation();
  const catalog = useProviderCatalog();
  const providers = (id?: string) =>
    navigate({ page: "models", tab: "providers", ...(id ? { id: providerSelectionId("provider", id) } : {}) });
  const local = (
    <Button variant="outline" onClick={() => navigate({ page: "models", tab: "local" })}>
      Use a local model
    </Button>
  );
  if (ready.kind === "vault") {
    const missing = ready.problem === "missing";
    return (
      <EmptyState
        icon={<KeyIcon />}
        title={vaultHeadline(ready.problem)}
        titleLevel={2}
        description="AiDEX cannot save keys or threads until the drive has a working vault."
        actions={
          <Button variant="primary" onClick={openUnlockScreen}>
            {missing ? "Create a passphrase" : "See what is wrong"}
          </Button>
        }
      />
    );
  }
  if (ready.kind === "key") {
    const { problem } = ready;
    return (
      <EmptyState
        icon={<KeyIcon />}
        title={keyHeadline(problem)}
        titleLevel={2}
        description={`${problem.missing ? "Add the key" : "Replace the key"} to use ${problem.name}, or choose another model.`}
        actions={
          <Button variant="primary" onClick={() => providers(problem.providerId)}>
            {problem.missing ? "Add the key" : "Replace the key"}
          </Button>
        }
      />
    );
  }
  if (ready.kind === "unlisted") {
    const { provider } = ready;
    return (
      <EmptyState
        icon={<KeyIcon />}
        title={unlistedHeadline(provider)}
        titleLevel={2}
        description={UNLISTED_HINTS[provider.reason]}
        actions={
          <>
            <Button variant="primary" onClick={() => void catalog.refresh().catch(() => undefined)}>
              Try again
            </Button>
            <Button variant="outline" onClick={() => providers(provider.providerId)}>
              Provider settings
            </Button>
            {local}
          </>
        }
      />
    );
  }
  if (ready.kind === "unread")
    return (
      <EmptyState
        icon={<KeyIcon />}
        title="Your models could not be read"
        titleLevel={2}
        description={ready.message}
        actions={
          <Button variant="primary" onClick={catalog.reload}>
            Try again
          </Button>
        }
      />
    );
  if (ready.kind === "agent-down")
    return (
      <EmptyState
        icon={<KeyIcon />}
        title={`${ready.name} cannot run yet`}
        titleLevel={2}
        description="Check it in the provider settings, or use another model."
        actions={
          <>
            <Button variant="primary" onClick={() => providers()}>
              Provider settings
            </Button>
            {local}
          </>
        }
      />
    );
  if (ready.kind === "none")
    return (
      <EmptyState
        icon={<KeyIcon />}
        title="No model is ready yet"
        titleLevel={2}
        description="Add a provider key or start a local model before you can send a message."
        actions={
          <>
            <Button variant="primary" onClick={() => providers()}>
              Add a provider key
            </Button>
            {local}
          </>
        }
      />
    );
  if (ready.kind === "loading")
    return (
      <Text tone="secondary" role="status">
        Checking your models…
      </Text>
    );
  return (
    <Stack gap={2}>
      <Heading level={2} size="title">
        What would you like to work on?
      </Heading>
      <Text tone="secondary">
        {ready.kind === "choose"
          ? "Choose a model below to start."
          : "Type below, or pick up a recent thread or project."}
      </Text>
    </Stack>
  );
}

function RecentThreads() {
  const { threads, projects, groups } = useThreads();
  const { navigate } = useNavigation();
  const now = useNow(60_000);
  const listed = [...groups.chats, ...[...groups.projects.values(), ...groups.spaces.values()].flat()]
    .sort((a, b) => lastActivity(b) - lastActivity(a))
    .slice(0, SHOWN);
  if (!threads.items || !listed.length) return null;
  const projectName = (id: string | null | undefined) => projects.items?.find((project) => project.id === id)?.name;
  return (
    <Stack gap={3}>
      <SectionHeader
        title="Recent threads"
        level={2}
        actions={
          <Button variant="ghost" onClick={() => navigate({ page: "history" })}>
            All threads
          </Button>
        }
      />
      <List aria-label="Recent threads">
        {listed.map((thread) => {
          const state = threadState(thread, now);
          return (
            <ListRow
              key={thread.id}
              media={<ChatIcon />}
              title={threadTitle(thread)}
              subtitle={projectName(thread.workspace_id)}
              meta={state ? [<StatusIndicator key="state" tone={TONES[state.tone as keyof typeof TONES] ?? "neutral"} label={state.label} />] : undefined}
              onSelect={() => navigate(threadRoute(thread))}
            />
          );
        })}
      </List>
    </Stack>
  );
}

function Projects({ selected, onPick }: { selected: string; onPick: (id: string) => void }) {
  const { projects } = useThreads();
  const { navigate } = useNavigation();
  if (!projects.items) return null;
  const listed = [...projects.items]
    .sort((a, b) => Date.parse(b.last_opened_at ?? "0") - Date.parse(a.last_opened_at ?? "0"))
    .slice(0, SHOWN);
  return (
    <Stack gap={3}>
      <SectionHeader
        title="Projects"
        level={2}
        actions={
          <Button variant="ghost" icon={<PlusIcon />} onClick={() => navigate({ page: "workspace-create" })}>
            Add project
          </Button>
        }
      />
      {listed.length ? (
        <List aria-label="Projects">
          {listed.map((project) => {
            const available = project.availability.state === "available";
            return (
              <ListRow
                key={project.id}
                media={<FolderIcon />}
                title={project.name}
                subtitle={available ? project.path : "The folder is not on this computer"}
                selected={project.id === selected}
                onSelect={available ? () => onPick(project.id === selected ? "" : project.id) : undefined}
              />
            );
          })}
        </List>
      ) : (
        <Text tone="secondary">No projects yet.</Text>
      )}
    </Stack>
  );
}
