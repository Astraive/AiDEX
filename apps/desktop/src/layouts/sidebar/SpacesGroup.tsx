import { LayersIcon } from "@aidex/ui/icons";
import { SidebarBranch, SidebarGroup } from "@aidex/ui/shell";
import { ErrorKind } from "@aidex/client/errors";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { foldedState } from "../../lib/threads";
import { ReadNotes } from "./ReadNotes";
import { ThreadList } from "./ThreadList";

/** The spaces of the drive with their threads. Without one there is nothing to show or do here yet. */
export function SpacesGroup() {
  const { route } = useNavigation();
  const { spaces, groups, folds, setFold } = useThreads();
  // The other lists already say that the drive is locked, and an older Core has no spaces.
  const failed = spaces.error && !spaces.error.is(ErrorKind.vaultLocked) && !spaces.error.is(ErrorKind.methodNotFound);
  if (!spaces.items?.length && !failed) return null;
  return (
    <SidebarGroup title="Spaces">
      <ReadNotes what="Spaces" list={spaces} />
      {spaces.items?.map(({ id, name }) => {
        const threads = groups.spaces.get(id) ?? [];
        const open = folds.get(id) ?? threads.length > 0;
        return (
          <SidebarBranch
            key={id}
            label={name}
            icon={<LayersIcon />}
            open={open}
            onOpenChange={(next) => setFold(id, next)}
            active={threads.some((thread) => thread.id === route.id)}
            {...(open ? {} : foldedState(threads))}
          >
            <ThreadList threads={threads} limit={5} />
          </SidebarBranch>
        );
      })}
    </SidebarGroup>
  );
}
