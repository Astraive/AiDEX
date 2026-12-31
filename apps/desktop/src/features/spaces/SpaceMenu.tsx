import { ArchiveIcon, ArrowRightIcon, MoreHorizontalIcon, RotateCcwIcon, SettingsIcon, TrashIcon } from "@aidex/ui/icons";
import { IconButton, Menu, MenuItem, MenuPopup, MenuSeparator, MenuTrigger } from "@aidex/ui/primitives";
import type { SpaceSummary } from "@aidex/client/dto/spaces";
import { useNavigation } from "../../app/providers/navigation";
import type { SpaceActions } from "./useSpaceActions";

type Props = {
  space: SpaceSummary;
  actions: SpaceActions;
  onDelete: () => void;
  /** Leaves out the ways to the page the menu is on. */
  onItsPage?: boolean;
};

/** What can be done with a space as a whole. */
export function SpaceMenu({ space, actions, onDelete, onItsPage = false }: Props) {
  const { navigate } = useNavigation();
  const { id, name } = space;
  const archived = space.archived_at !== undefined;
  return (
    <Menu>
      <MenuTrigger
        render={<IconButton size="sm" label={`Options for ${name}`} tooltip="Options" icon={<MoreHorizontalIcon />} />}
      />
      <MenuPopup align={onItsPage ? "end" : "start"}>
        {onItsPage ? null : (
          <>
            <MenuItem icon={<ArrowRightIcon />} onClick={() => navigate({ page: "space", id, tab: "threads" })}>
              Open space
            </MenuItem>
            <MenuItem icon={<SettingsIcon />} onClick={() => navigate({ page: "space", id, tab: "settings" })}>
              Space settings
            </MenuItem>
            <MenuSeparator />
          </>
        )}
        {archived ? (
          <MenuItem icon={<RotateCcwIcon />} onClick={() => actions.restore(space)}>
            Restore
          </MenuItem>
        ) : (
          <MenuItem icon={<ArchiveIcon />} onClick={() => actions.archive(space)}>
            Archive
          </MenuItem>
        )}
        <MenuItem icon={<TrashIcon />} tone="danger" onClick={onDelete}>
          Delete…
        </MenuItem>
      </MenuPopup>
    </Menu>
  );
}
