import { useRef, useState } from "react";
import { EmptyState, List, ListRow, Notice, PageHeader, formatDateTime } from "@aidex/ui/components";
import { SpaceIcon } from "@aidex/ui/components/spaces";
import { PageFrame } from "@aidex/ui/desktop";
import { AlertTriangleIcon, LayersIcon, PlusIcon } from "@aidex/ui/icons";
import { Button, Stack, Text } from "@aidex/ui/primitives";
import { SectionHeader } from "@aidex/ui/shell";
import type { SpaceSummary } from "@aidex/client/dto/spaces";
import { ErrorKind } from "@aidex/client/errors";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { firstControl, useRemovalFocus } from "../../hooks/useRemovalFocus";
import { CoreStatusNotice } from "../system/CoreStatusNotice";
import { LockedNotice } from "../system/LockedNotice";
import { DeleteSpaceDialog } from "./DeleteSpaceDialog";
import { SpaceMenu } from "./SpaceMenu";
import { countThreads, SPACE_PURPOSE, spaceProblem } from "./spaceText";
import { useSpaceActions } from "./useSpaceActions";

/** Every space of the drive, also those that are archived or cannot be read. */
export function SpacesPage() {
  const { navigate } = useNavigation();
  const { allSpaces, spaces } = useThreads();
  const { daemonRunning } = useAidexStatus();
  const [deleting, setDeleting] = useState<{ id: string; name?: string }>();
  const all = allSpaces?.spaces ?? [];
  const active = all.filter(({ archived_at }) => archived_at === undefined);
  const archived = all.filter(({ archived_at }) => archived_at !== undefined);
  const unreadable = allSpaces?.unreadable ?? [];

  const newRef = useRef<HTMLButtonElement>(null);
  const rows = useRef(new Map<string, HTMLElement>());
  // A space that is archived or restored leaves the one list for the other.
  const placeOf = (id: string) => (archived.some((space) => space.id === id) ? `archived ${id}` : id);
  const order = [...active, ...archived].map(({ id }) => placeOf(id)).concat(unreadable);
  const removal = useRemovalFocus(
    order,
    (index) => firstControl(rows.current.get(order[index] ?? "")),
    () => newRef.current,
  );
  const removed = (id: string) => removal.removed(placeOf(id));
  const actions = useSpaceActions(removed);
  const track = (id: string) => (row: HTMLElement | null) => {
    const place = placeOf(id);
    if (row) rows.current.set(place, row);
    return () => void rows.current.delete(place);
  };

  const row = (space: SpaceSummary) => (
    <ListRow
      key={space.id}
      ref={track(space.id)}
      media={<SpaceIcon icon={space.icon} color={space.color} />}
      title={space.name}
      subtitle={countThreads(space.conversations)}
      meta={[`Changed ${formatDateTime(new Date(space.updated_at))}`]}
      onSelect={() => navigate({ page: "space", id: space.id, tab: "threads" })}
      trailing={<SpaceMenu space={space} actions={actions} onDelete={() => setDeleting(space)} />}
    />
  );

  return (
    <PageFrame>
      <Stack gap={5}>
        <PageHeader
          title="Spaces"
          description={SPACE_PURPOSE}
          actions={
            <Button ref={newRef} variant="primary" icon={<PlusIcon />} onClick={() => navigate({ page: "space-create" })}>
              New space
            </Button>
          }
        />
        <CoreStatusNotice requires="daemon" />
        {spaces.error?.is(ErrorKind.vaultLocked) ? (
          <LockedNotice>Unlock the drive to see its spaces.</LockedNotice>
        ) : spaces.error ? (
          <Notice tone="danger">
            {spaces.error.is(ErrorKind.methodNotFound)
              ? "This version of AiDEX Core has no spaces."
              : `The spaces could not be read: ${spaceProblem(spaces.error)}`}
          </Notice>
        ) : null}
        {daemonRunning && !allSpaces && !spaces.error ? <Text tone="muted">Loading…</Text> : null}
        {allSpaces && !order.length ? (
          <EmptyState
            icon={<LayersIcon />}
            titleLevel={2}
            title="No spaces yet"
            description="Create one for a subject you come back to, and move threads into it."
          />
        ) : null}
        {active.length ? (
          <List aria-label="Spaces" metaWidth="13rem">
            {active.map(row)}
          </List>
        ) : null}
        {archived.length ? (
          <Stack gap={3}>
            <SectionHeader title="Archived" />
            <List aria-label="Archived spaces" metaWidth="13rem">
              {archived.map(row)}
            </List>
          </Stack>
        ) : null}
        {unreadable.length ? (
          <Stack gap={3}>
            <SectionHeader title="Not readable" />
            <Notice>These are damaged, or a newer version of AiDEX saved them. Their threads are under Projects and Chats.</Notice>
            <List aria-label="Spaces that cannot be read">
              {unreadable.map((id) => (
                <ListRow
                  key={id}
                  ref={track(id)}
                  media={<AlertTriangleIcon />}
                  title="Space that cannot be read"
                  subtitle={id}
                  trailing={
                    <Button variant="ghost" aria-haspopup="dialog" onClick={() => setDeleting({ id })}>
                      Delete…
                    </Button>
                  }
                />
              ))}
            </List>
          </Stack>
        ) : null}
      </Stack>
      <DeleteSpaceDialog
        space={deleting}
        onClose={() => setDeleting(undefined)}
        onDeleted={removed}
        returnFocus={removal.returnFocus}
      />
    </PageFrame>
  );
}
