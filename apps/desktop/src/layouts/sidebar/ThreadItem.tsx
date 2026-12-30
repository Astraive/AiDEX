import type { Ref } from "react";
import { formatDateTime } from "@aidex/ui/components";
import {
  ArchiveIcon,
  CheckIcon,
  ClockIcon,
  EyeIcon,
  MoreHorizontalIcon,
  PencilIcon,
  PinIcon,
  TrashIcon,
} from "@aidex/ui/icons";
import {
  IconButton,
  Menu,
  MenuItem,
  MenuPopup,
  MenuSeparator,
  MenuSub,
  MenuSubPopup,
  MenuSubTrigger,
  MenuTrigger,
  Tooltip,
  type MenuItemProps,
} from "@aidex/ui/primitives";
import { ThreadRow } from "@aidex/ui/shell";
import type { SessionSummary } from "@aidex/client/dto/sessions";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { useNow } from "../../hooks/useNow";
import { isWorking, lastActivity, needsApproval, shortAge, snoozeChoices, threadRoute, threadState, threadTitle } from "../../lib/threads";
import type { ThreadActions } from "./useThreadActions";

type Props = {
  thread: SessionSummary;
  actions: ThreadActions;
  onRename: () => void;
  onDelete: () => void;
  ref?: Ref<HTMLButtonElement>;
};

const MINUTE = 60_000;

/** One thread in the sidebar: what it is doing, when it last changed, and a menu. */
export function ThreadItem({ thread, actions, onRename, onDelete, ref }: Props) {
  const { route, navigate } = useNavigation();
  const { runStarts } = useThreads();
  const working = isWorking(thread);
  const since = working ? runStarts.get(thread.id) : undefined;
  // Seconds only count for the first minute of a run.
  const now = useNow(since !== undefined && Date.now() - since < MINUTE ? 1000 : MINUTE / 2);
  const title = threadTitle(thread);
  const time = lastActivity(thread);
  const unread = thread.unread ?? false;
  const pinned = thread.pinned ?? false;
  // Core refuses to delete a thread whose run is under way. Put aside, it would leave the sidebar, and
  // with it the only sign of what the run does or needs.
  const waits = needsApproval(thread) ? "Possible once you have answered its request." : undefined;
  const underWay = working ? "Possible once it has stopped working." : waits;
  return (
    <ThreadRow
      ref={ref}
      title={title}
      status={threadState(thread, now, since)}
      // A run that is under way says how long it takes instead.
      time={working || !time ? undefined : shortAge(time, now)}
      timeLabel={time ? `Last changed ${formatDateTime(new Date(time))}` : undefined}
      unread={unread}
      pinned={pinned}
      active={route.id === thread.id}
      onSelect={() => navigate(threadRoute(thread))}
      menu={
        <Menu>
          <MenuTrigger
            render={
              <IconButton size="sm" label={`Options for ${title}`} tooltip="Options" icon={<MoreHorizontalIcon />} />
            }
          />
          <MenuPopup align="start">
            <MenuItem icon={<PencilIcon />} onClick={onRename}>
              Rename
            </MenuItem>
            <MenuItem icon={<PinIcon />} onClick={() => actions.pin(thread, !pinned)}>
              {pinned ? "Unpin" : "Pin"}
            </MenuItem>
            <MenuItem icon={<EyeIcon />} onClick={() => actions.markUnread(thread, !unread)}>
              {unread ? "Mark as read" : "Mark as unread"}
            </MenuItem>
            <MenuSeparator />
            {/* One that works comes back once it needs an answer. One that waits already has asked. */}
            {waits ? (
              <HeldMenuItem heldBecause={waits} icon={<ClockIcon />}>
                Snooze
              </HeldMenuItem>
            ) : (
              <MenuSub>
                <MenuSubTrigger icon={<ClockIcon />}>Snooze</MenuSubTrigger>
                <MenuSubPopup>
                  {snoozeChoices(now).map(({ label, until }) => (
                    <MenuItem key={label} onClick={() => actions.snooze(thread, until)}>
                      {label}
                    </MenuItem>
                  ))}
                </MenuSubPopup>
              </MenuSub>
            )}
            <HeldMenuItem heldBecause={underWay} icon={<CheckIcon />} onClick={() => actions.settle(thread)}>
              Mark as done
            </HeldMenuItem>
            <HeldMenuItem heldBecause={underWay} icon={<ArchiveIcon />} onClick={() => actions.archive(thread)}>
              Archive
            </HeldMenuItem>
            <MenuSeparator />
            <HeldMenuItem heldBecause={underWay} icon={<TrashIcon />} tone="danger" onClick={onDelete}>
              Delete
            </HeldMenuItem>
          </MenuPopup>
        </Menu>
      }
    />
  );
}

/** A menu item that is disabled, and says why, while there is a reason. */
function HeldMenuItem({ heldBecause, ...item }: MenuItemProps & { heldBecause: string | undefined }) {
  const held = heldBecause !== undefined;
  return (
    <Tooltip content={heldBecause} side="right" disabled={!held} describe={held}>
      <MenuItem {...item} disabled={held} />
    </Tooltip>
  );
}
