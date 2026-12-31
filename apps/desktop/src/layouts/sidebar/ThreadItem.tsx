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
} from "@aidex/ui/primitives";
import { ThreadRow } from "@aidex/ui/shell";
import type { SessionSummary } from "@aidex/client/dto/sessions";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { MoveToSpaceItems } from "../../features/spaces/MoveToSpaceItems";
import { useNow } from "../../hooks/useNow";
import { heldBecause, isWorking, lastActivity, shortAge, snoozeChoices, threadRoute, threadState, threadTitle } from "../../lib/threads";
import { HeldMenuItem } from "./HeldMenuItem";
import { useThreadDrag } from "./threadDrag";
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
  const { setDragged } = useThreadDrag();
  const working = isWorking(thread);
  const since = working ? runStarts.get(thread.id) : undefined;
  // Seconds only count for the first minute of a run.
  const now = useNow(since !== undefined && Date.now() - since < MINUTE ? 1000 : MINUTE / 2);
  const title = threadTitle(thread);
  const time = lastActivity(thread);
  const unread = thread.unread ?? false;
  const pinned = thread.pinned ?? false;
  const underWay = heldBecause(thread);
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
      drag={{ onStart: () => setDragged(thread), onEnd: () => setDragged(undefined) }}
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
            <MoveToSpaceItems thread={thread} heldBecause={underWay} onMove={(space) => actions.move(thread, space)} />
            <MenuSeparator />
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
