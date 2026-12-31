import { useRef, useState } from "react";
import { SpaceIcon } from "@aidex/ui/components/spaces";
import { AlertTriangleIcon, ListIcon, MinusIcon, PlusIcon } from "@aidex/ui/icons";
import { IconButton } from "@aidex/ui/primitives";
import { SidebarBranch, SidebarDrop, SidebarGroup, SidebarLink, SidebarNote } from "@aidex/ui/shell";
import { ErrorKind } from "@aidex/client/errors";
import type { SpaceSummary } from "@aidex/client/dto/spaces";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { DeleteSpaceDialog } from "../../features/spaces/DeleteSpaceDialog";
import { findThread } from "../../features/spaces/findThread";
import { SpaceMenu } from "../../features/spaces/SpaceMenu";
import { useSpaceActions } from "../../features/spaces/useSpaceActions";
import { useRemovalFocus } from "../../hooks/useRemovalFocus";
import { viewOf } from "../../lib/places";
import { foldedState } from "../../lib/threads";
import { ReadNotes } from "./ReadNotes";
import { useThreadDrag } from "./threadDrag";
import { ThreadList } from "./ThreadList";
import { useThreadActions } from "./useThreadActions";

const nothing = () => {};

/** The spaces of the drive with their threads. A thread dragged onto one moves into it. */
export function SpacesGroup() {
  const { route, navigate, replace } = useNavigation();
  const { spaces, allSpaces, groups, folds, setFold } = useThreads();
  const { dragged, setDragged } = useThreadDrag();
  const { move } = useThreadActions(nothing);
  const [deleting, setDeleting] = useState<SpaceSummary>();
  const newRef = useRef<HTMLButtonElement>(null);
  const rows = useRef(new Map<string, HTMLButtonElement>());
  const ids = spaces.items?.map(({ id }) => id) ?? [];
  const removal = useRemovalFocus(
    ids,
    (index) => rows.current.get(ids[index] ?? ""),
    () => newRef.current,
  );
  const actions = useSpaceActions(removal.removed);

  // The other lists already say that the drive is locked, and an older Core has no spaces.
  const failed = spaces.error && !spaces.error.is(ErrorKind.vaultLocked) && !spaces.error.is(ErrorKind.methodNotFound);
  if (!spaces.items && !failed) return null;

  const drop = (space: SpaceSummary | undefined) => () => {
    if (dragged) move(dragged, space);
    setDragged(undefined);
  };
  const unreadable = allSpaces?.unreadable ?? [];
  return (
    <SidebarGroup
      title="Spaces"
      actions={
        <>
          {allSpaces && (allSpaces.spaces.length || unreadable.length) ? (
            <IconButton size="sm" label="All spaces" icon={<ListIcon />} onClick={() => navigate({ page: "spaces" })} />
          ) : null}
          <IconButton
            ref={newRef}
            size="sm"
            label="New space"
            icon={<PlusIcon />}
            onClick={() => navigate({ page: "space-create" })}
          />
        </>
      }
    >
      <ReadNotes what="Spaces" list={spaces} />
      {spaces.items?.length === 0 && !unreadable.length ? <SidebarNote>{allSpaces?.spaces.length ? "All spaces are archived" : "No spaces yet"}</SidebarNote> : null}
      {spaces.items?.map((space) => {
        const { id, name, icon, color } = space;
        const threads = groups.spaces.get(id) ?? [];
        const shown = route.page === "space" && route.id === id;
        const open = folds.get(id) ?? threads.length > 0;
        return (
          <SidebarBranch
            key={id}
            ref={(row) => {
              if (row) rows.current.set(id, row);
              return () => void rows.current.delete(id);
            }}
            label={name}
            icon={<SpaceIcon icon={icon} color={color} />}
            open={open}
            onOpenChange={(next) => setFold(id, next)}
            active={shown || threads.some((thread) => thread.id === route.id)}
            {...(open ? {} : foldedState(threads))}
            onDrop={dragged && dragged.space_id !== id ? drop(space) : undefined}
            actions={
              <>
                <IconButton
                  size="sm"
                  label={`New thread in ${name}`}
                  icon={<PlusIcon />}
                  onClick={() => (shown ? replace : navigate)({ page: "space", id })}
                />
                <SpaceMenu space={space} actions={actions} onDelete={() => setDeleting(space)} />
              </>
            }
          >
            <ThreadList threads={threads} limit={5} />
          </SidebarBranch>
        );
      })}
      {unreadable.map((id) => (
        <SidebarLink
          key={id}
          label="Space that cannot be read"
          icon={<AlertTriangleIcon />}
          active={route.page === "space" && route.id === id}
          onSelect={() => navigate({ page: "space", id })}
        />
      ))}
      {dragged?.space_id !== undefined ? (
        <SidebarDrop label="Remove from space" icon={<MinusIcon />} onDrop={drop(undefined)} />
      ) : null}
      <DeleteSpaceDialog
        space={deleting}
        onClose={() => setDeleting(undefined)}
        onDeleted={async (id, withThreads) => {
          removal.removed(id);
          if (route.page === "space" && route.id === id) replace({ page: "spaces" });
          if (!withThreads || !route.id || viewOf(route) !== "thread") return;
          // The sidebar does not list every thread of a space, so AiDEX Core says whether the open one is left.
          const isLeft = await findThread(route.id).then(Boolean, () => true);
          if (!isLeft) replace({ page: "chat" });
        }}
        returnFocus={removal.returnFocus}
      />
    </SidebarGroup>
  );
}
