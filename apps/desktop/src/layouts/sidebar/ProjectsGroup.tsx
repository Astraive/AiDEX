import { FolderIcon, PlusIcon, SettingsIcon } from "@aidex/ui/icons";
import { IconButton } from "@aidex/ui/primitives";
import { SidebarBranch, SidebarGroup, SidebarNote } from "@aidex/ui/shell";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { foldedState } from "../../lib/threads";
import { useShell } from "../shell";
import { ReadNotes } from "./ReadNotes";
import { ThreadList } from "./ThreadList";

/** Every project of the drive with its threads. One without threads starts folded. */
export function ProjectsGroup() {
  const { route, navigate } = useNavigation();
  const { startNewSession } = useShell();
  const { projects, groups, folds, setFold } = useThreads();
  return (
    <SidebarGroup
      title="Projects"
      actions={
        <IconButton
          size="sm"
          label="Add project"
          icon={<PlusIcon />}
          onClick={() => navigate({ page: "workspace-create" })}
        />
      }
    >
      <ReadNotes what="Projects" list={projects} />
      {projects.items?.length === 0 ? <SidebarNote>No projects yet</SidebarNote> : null}
      {projects.items?.map(({ id, name, availability }) => {
        const threads = groups.projects.get(id) ?? [];
        const available = availability.state === "available";
        const shown = route.page === "workspace" && route.id === id;
        const open = folds.get(id) ?? threads.length > 0;
        const state = open ? {} : foldedState(threads);
        return (
          <SidebarBranch
            key={id}
            label={name}
            icon={<FolderIcon />}
            open={open}
            onOpenChange={(next) => setFold(id, next)}
            active={shown || threads.some((thread) => thread.id === route.id)}
            attention={state.attention}
            note={available ? state.note : "Unavailable"}
            actions={
              <>
                {available ? (
                  <IconButton
                    size="sm"
                    label={`New thread in ${name}`}
                    icon={<PlusIcon />}
                    onClick={() => startNewSession(id)}
                  />
                ) : null}
                <IconButton
                  size="sm"
                  label={`Project page of ${name}`}
                  tooltip="Project page"
                  icon={<SettingsIcon />}
                  onClick={() => navigate({ page: "workspace", id })}
                />
              </>
            }
          >
            <ThreadList threads={threads} limit={5} />
          </SidebarBranch>
        );
      })}
    </SidebarGroup>
  );
}
