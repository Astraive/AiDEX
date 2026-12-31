import { SpaceIcon } from "@aidex/ui/components/spaces";
import { LayersIcon, MinusIcon, PlusIcon } from "@aidex/ui/icons";
import { MenuItem, MenuSeparator, MenuSub, MenuSubPopup, MenuSubTrigger } from "@aidex/ui/primitives";
import type { SessionSummary } from "@aidex/client/dto/sessions";
import type { SpaceSummary } from "@aidex/client/dto/spaces";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { HeldMenuItem } from "../../layouts/sidebar/HeldMenuItem";

type Props = {
  thread: SessionSummary;
  /** Why the thread cannot move now. */
  heldBecause: string | undefined;
  /** Into this space, or out of the one the thread is in. */
  onMove: (space: SpaceSummary | undefined) => void;
};

/** The items of a thread's menu that move it. They do all that dragging its row does, from the keyboard. */
export function MoveToSpaceItems({ thread, heldBecause, onMove }: Props) {
  const { navigate } = useNavigation();
  const { spaces } = useThreads();
  // A locked drive, or an AiDEX Core from before there were spaces.
  if (!spaces.items) return null;
  if (heldBecause !== undefined) {
    return (
      <HeldMenuItem heldBecause={heldBecause} icon={<LayersIcon />}>
        Move to space
      </HeldMenuItem>
    );
  }
  const others = spaces.items.filter(({ id }) => id !== thread.space_id);
  return (
    <>
      <MenuSub>
        <MenuSubTrigger icon={<LayersIcon />}>Move to space</MenuSubTrigger>
        <MenuSubPopup>
          {others.map((space) => (
            <MenuItem
              key={space.id}
              icon={<SpaceIcon icon={space.icon} color={space.color} />}
              onClick={() => onMove(space)}
            >
              {space.name}
            </MenuItem>
          ))}
          {others.length ? <MenuSeparator /> : null}
          <MenuItem icon={<PlusIcon />} onClick={() => navigate({ page: "space-create", id: thread.id })}>
            New space…
          </MenuItem>
        </MenuSubPopup>
      </MenuSub>
      {thread.space_id === undefined ? null : (
        <MenuItem icon={<MinusIcon />} onClick={() => onMove(undefined)}>
          Remove from space
        </MenuItem>
      )}
    </>
  );
}
