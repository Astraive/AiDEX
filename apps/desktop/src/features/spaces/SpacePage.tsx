import { useEffect, useRef, useState, type ReactNode } from "react";
import { EmptyState, Notice, PageHeader } from "@aidex/ui/components";
import { SpaceHeader } from "@aidex/ui/components/spaces";
import { PageFrame } from "@aidex/ui/desktop";
import { LayersIcon, RefreshIcon, RotateCcwIcon, TrashIcon } from "@aidex/ui/icons";
import { Badge, Button, Split, Stack, TabPanel, Tabs, Text } from "@aidex/ui/primitives";
import { ErrorKind } from "@aidex/client/errors";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { useRpc } from "../../hooks/useRpc";
import { tabOf } from "../../lib/routes";
import { CoreStatusNotice } from "../system/CoreStatusNotice";
import { LockedNotice } from "../system/LockedNotice";
import { AddThreadsDialog } from "./AddThreadsDialog";
import { DeleteSpaceDialog } from "./DeleteSpaceDialog";
import { SpaceComposer, type PendingThread } from "./SpaceComposer";
import { SpaceMenu } from "./SpaceMenu";
import { SpaceOverview } from "./SpaceOverview";
import { SpaceSettings } from "./SpaceSettings";
import { SpacesPage } from "./SpacesPage";
import { SpaceThreads } from "./SpaceThreads";
import { refusalOf, SPACE_PURPOSE, spaceProblem } from "./spaceText";
import { useSpaceActions } from "./useSpaceActions";

const TABS_ID = "space-tabs";
const TABS = [
  { value: "threads", label: "Threads" },
  { value: "settings", label: "Settings" },
] as const;

export function SpacePage() {
  const { route } = useNavigation();
  return route.id ? <OneSpace id={route.id} /> : <SpacesPage />;
}

/** The home of a space: a new thread in it, the threads there are, and what they share. */
function OneSpace({ id }: { id: string }) {
  const { route, navigate, replace } = useNavigation();
  const { allSpaces, threads } = useThreads();
  const tab = tabOf(route, "space");
  const read = useRpc("space.get", { id });
  const { refetch } = read;
  // Read again with the lists: this space may have changed, here or in another window.
  useEffect(refetch, [allSpaces, threads.items, refetch]);
  const pending = useRef<PendingThread>({ text: "" });
  const [adding, setAdding] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const actions = useSpaceActions();

  const space = read.data;
  // The list has the name already, so the title is there from the start.
  const summary = space ?? allSpaces?.spaces.find((one) => one.id === id);
  const archived = summary?.archived_at !== undefined;

  const dialogs = (
    <DeleteSpaceDialog
      space={deleting ? { id, name: summary?.name } : undefined}
      onClose={() => setDeleting(false)}
      onDeleted={() => replace({ page: "spaces" })}
    />
  );
  const allSpacesButton = <Button onClick={() => navigate({ page: "spaces" })}>All spaces</Button>;

  if (read.error || !summary) {
    const unreadable = read.error !== null && refusalOf(read.error) === "unreadable";
    let content: ReactNode = <Text tone="muted">Loading…</Text>;
    if (read.error?.is(ErrorKind.vaultLocked)) content = <LockedNotice>Unlock the drive to open this space.</LockedNotice>;
    else if (read.error?.is("not_found"))
      content = (
        <EmptyState
          icon={<LayersIcon />}
          titleLevel={2}
          title="This space is not on the drive"
          description="It was deleted, or it is on another drive."
          actions={allSpacesButton}
        />
      );
    else if (unreadable)
      content = (
        <EmptyState
          icon={<LayersIcon />}
          titleLevel={2}
          title="This space cannot be read"
          description="It is damaged, or a newer version of AiDEX saved it. Its threads are listed under Projects and Chats."
          actions={
            <>
              {allSpacesButton}
              <Button variant="danger" icon={<TrashIcon />} onClick={() => setDeleting(true)}>
                Delete space…
              </Button>
            </>
          }
        />
      );
    else if (read.error)
      content = (
        <Notice tone="danger" role="alert">
          <Stack gap={3} align="start">
            <Text as="span">The space could not be read: {spaceProblem(read.error)}</Text>
            <Button icon={<RefreshIcon />} onClick={refetch}>
              Try again
            </Button>
          </Stack>
        </Notice>
      );
    return (
      <PageFrame>
        <Stack gap={5}>
          <PageHeader title="Space" />
          <CoreStatusNotice requires="daemon" />
          {content}
        </Stack>
        {dialogs}
      </PageFrame>
    );
  }

  return (
    <PageFrame>
      <Stack gap={5}>
        <SpaceHeader
          icon={summary.icon}
          color={summary.color}
          name={summary.name}
          description={SPACE_PURPOSE}
          status={archived ? <Badge tone="neutral">Archived</Badge> : null}
          actions={<SpaceMenu space={summary} actions={actions} onDelete={() => setDeleting(true)} onItsPage />}
        />
        <Tabs
          id={TABS_ID}
          label="Space sections"
          variant="underline"
          items={TABS}
          value={tab}
          onValueChange={(next) => replace({ page: "space", id, tab: next })}
        />
        <TabPanel tabsId={TABS_ID} value={tab}>
          {!space ? (
            <Text tone="muted">Loading…</Text>
          ) : tab === "settings" ? (
            <SpaceSettings space={space} onSaved={refetch} actions={actions} onDelete={() => setDeleting(true)} />
          ) : (
            <Stack gap={6}>
              {archived ? (
                <Notice>
                  <Stack gap={3} align="start">
                    <Text as="span">This space is archived. Restore it to start threads in it.</Text>
                    <Button icon={<RotateCcwIcon />} onClick={() => actions.restore(summary)}>
                      Restore
                    </Button>
                  </Stack>
                </Notice>
              ) : (
                <SpaceComposer space={space} pending={pending} />
              )}
              <Split emphasis="start">
                <SpaceThreads space={space} onAdd={archived ? undefined : () => setAdding(true)} />
                <SpaceOverview space={space} onEdit={() => replace({ page: "space", id, tab: "settings" })} />
              </Split>
            </Stack>
          )}
        </TabPanel>
      </Stack>
      <AddThreadsDialog space={summary} open={adding} onClose={() => setAdding(false)} />
      {dialogs}
    </PageFrame>
  );
}
