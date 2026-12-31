import { SpaceIcon } from "@aidex/ui/components/spaces";
import { FolderIcon } from "@aidex/ui/icons";
import type { Crumb } from "@aidex/ui/shell";
import { useNavigation } from "../app/providers/navigation";
import { useThreads } from "../app/providers/threads";
import { viewOf } from "../lib/places";

/** Where the page is: the space and the project of a thread, or the area a page belongs to. */
export function useCrumbs(): readonly Crumb[] {
  const { route, navigate } = useNavigation();
  const { threads, projects, spaces } = useThreads();
  if (viewOf(route) === "settings") return [{ label: "Settings" }];
  if (route.page === "workspace" || route.page === "workspace-create") {
    return [{ label: "Projects", onSelect: () => navigate({ page: "workspaces" }) }];
  }
  if (route.page === "space" || route.page === "space-create") {
    return [{ label: "Spaces", onSelect: () => navigate({ page: "spaces" }) }];
  }
  if (viewOf(route) !== "thread") return [];
  const thread = threads.items?.find(({ id }) => id === route.id);
  const space = spaces.items?.find(({ id }) => id === thread?.space_id);
  const project = projects.items?.find(({ id }) => id === thread?.workspace_id);
  return [
    ...(space
      ? [
          {
            label: space.name,
            icon: <SpaceIcon icon={space.icon} color={space.color} />,
            onSelect: () => navigate({ page: "space", id: space.id, tab: "threads" }),
          },
        ]
      : []),
    ...(project
      ? [
          {
            label: project.name,
            icon: <FolderIcon />,
            onSelect: () => navigate({ page: "workspace", id: project.id }),
          },
        ]
      : []),
  ];
}
