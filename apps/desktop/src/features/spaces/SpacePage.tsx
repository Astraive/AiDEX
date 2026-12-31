import { useEffect, useRef, useState, type ReactNode } from "react";
import { EmptyState, Notice, PageHeader } from "@aidex/ui/components";
import { SpaceHeader } from "@aidex/ui/components/spaces";
import { PageFrame } from "@aidex/ui/desktop";
import { LayersIcon, RefreshIcon, RotateCcwIcon, TrashIcon } from "@aidex/ui/icons";
import { Badge, Button, Split, Stack, TabPanel, Tabs, Text } from "@aidex/ui/primitives";
import { ErrorKind } from "@aidex/client/errors";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { useFocusAfter } from "../../hooks/useFocusAfter";
import { tabOf, type PageTab } from "../../lib/routes";
import { createStore } from "../../lib/store";
import { CoreStatusNotice } from "../system/CoreStatusNotice";
import { LockedNotice } from "../system/LockedNotice";
import { AddThreadsDialog } from "./AddThreadsDialog";
import { DeleteSpaceDialog } from "./DeleteSpaceDialog";
import { NOTHING_WRITTEN } from "./pendingThread";
import { SpaceComposer } from "./SpaceComposer";
import { isChanged } from "./spaceDraft";
import { SpaceMenu } from "./SpaceMenu";
import { SpaceOverview } from "./SpaceOverview";
import { SpaceSettings, type SettingsEdit } from "./SpaceSettings";
import { SpacesPage } from "./SpacesPage";
import { SpaceThreads } from "./SpaceThreads";
import { refusalOf, SPACE_PURPOSE, spaceProblem } from "./spaceText";
import { useSpace } from "./useSpace";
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
  const { allSpaces } = useThreads();
  const tab = tabOf(route, "space");
  const { space, error, loading, refetch } = useSpace(id);
  // What the user is in the middle of outlives the tab it is on.
  const [pending] = useState(() => createStore(NOTHING_WRITTEN));
  const [edit] = useState(() => createStore<SettingsEdit>({ busy: false }));
  const shown = useRef<PageTab<"space">>(undefined);
  useEffect(() => {
    shown.current = tab;
    return () => {
      shown.current = undefined;
    };
  }, [tab]);
  const [adding, setAdding] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const actions = useSpaceActions();

  // The list has the name already, so the title is there from the start.
  const summary = space ?? allSpaces?.spaces.find((one) => one.id === id);
  const archived = summary?.archived_at !== undefined;
  // "Try again" and "Restore" go with their notices once they worked.
  const titleRef = useRef<HTMLHeadingElement>(null);
  useFocusAfter(error !== null, titleRef);
  const fieldRef = useRef<HTMLTextAreaElement>(null);
  useFocusAfter(archived, fieldRef);

  const dialogs = (
    <DeleteSpaceDialog
      space={deleting ? { id, name: summary?.name } : undefined}
      onClose={() => setDeleting(false)}
      onDeleted={() => replace({ page: "spaces" })}
    />
  );
  const allSpacesButton = <Button onClick={() => navigate({ page: "spaces" })}>All spaces</Button>;

  const failure = error ? (
    <Notice tone="danger" role="alert">
      <Stack gap={3} align="start">
        <Text as="span">
          {space ? "The space could not be read again, so this may be out of date: " : "The space could not be read: "}
          {spaceProblem(error)}
        </Text>
        <Button icon={<RefreshIcon />} onClick={refetch}>
          Try again
        </Button>
      </Stack>
    </Notice>
  ) : null;

  if (!summary || (error && !space)) {
    let content: ReactNode = failure ?? (loading ? <Text tone="muted">Loading…</Text> : null);
    if (error?.is(ErrorKind.vaultLocked)) {
      const { form } = edit.get();
      const unsaved = pending.get().text.trim() || (form && isChanged(form.base, form.draft));
      content = (
        <LockedNotice>
          Unlock the drive to open this space.
          {unsaved ? " AiDEX starts over for that, so what you have not sent or saved here is lost." : null}
        </LockedNotice>
      );
    } else if (error?.is("not_found"))
      content = (
        <EmptyState
          icon={<LayersIcon />}
          titleLevel={2}
          title="This space is not on the drive"
          description="It was deleted, or it is on another drive."
          actions={allSpacesButton}
        />
      );
    else if (error && refusalOf(error) === "unreadable")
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
    return (
      <PageFrame>
        <Stack gap={5}>
          <PageHeader title="Space" titleRef={titleRef} />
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
          titleRef={titleRef}
        />
        {failure}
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
            <SpaceSettings
              space={space}
              edit={edit}
              shown={shown}
              onSaved={refetch}
              actions={actions}
              onDelete={() => setDeleting(true)}
            />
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
                <SpaceComposer space={space} pending={pending} shown={shown} fieldRef={fieldRef} />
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
