import { useEffect, useRef, useState } from "react";
import { List, ListRow, Notice, formatDateTime } from "@aidex/ui/components";
import { ChatIcon, BotIcon, MoreHorizontalIcon, PlusIcon } from "@aidex/ui/icons";
import { Button, IconButton, Menu, MenuPopup, MenuTrigger, Stack, Text } from "@aidex/ui/primitives";
import { SectionHeader } from "@aidex/ui/shell";
import type { Space } from "@aidex/client/dto/spaces";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { firstControl, useRemovalFocus } from "../../hooks/useRemovalFocus";
import { useRpc } from "../../hooks/useRpc";
import { useThreadActions } from "../../layouts/sidebar/useThreadActions";
import { asideLabel, heldBecause, lastActivity, threadRoute, threadState, threadTitle } from "../../lib/threads";
import { pageRangeLabel } from "../sessions/pageRange";
import { MoveToSpaceItems } from "./MoveToSpaceItems";

const PAGE_SIZE = 50;

/** Every thread of the space, also those the sidebar leaves out because they are done, snoozed or archived. */
export function SpaceThreads({ space, onAdd }: { space: Space; onAdd?: () => void }) {
  const { navigate } = useNavigation();
  const { threads } = useThreads();
  const [offset, setOffset] = useState(0);
  const page = useRpc("conversation.list", { space_id: space.id, offset, limit: PAGE_SIZE });
  // The sidebar was read again because a thread changed, here or elsewhere.
  const { refetch, data } = page;
  useEffect(refetch, [threads.items, refetch]);
  useEffect(() => {
    // The last thread of the last page left: show the page before.
    if (data && !data.sessions.length && offset > 0) setOffset(Math.max(0, offset - PAGE_SIZE));
  }, [data, offset]);
  const sessions = data?.sessions ?? [];
  // While the next page is read, the buttons stay, and so does the focus on them.
  const total = useRef(0);
  if (data) total.current = data.total_sessions;
  const listRef = useRef<HTMLUListElement>(null);
  const addRef = useRef<HTMLButtonElement>(null);
  const titleRef = useRef<HTMLHeadingElement>(null);
  const removal = useRemovalFocus(
    sessions.map(({ id }) => id),
    (index) => firstControl(listRef.current?.children[index]),
    () => addRef.current ?? titleRef.current,
  );
  const actions = useThreadActions(removal.removed);
  const now = Date.now();
  return (
    <Stack gap={3}>
      <SectionHeader
        title="Threads"
        titleRef={titleRef}
        meta={data ? String(data.total_sessions) : undefined}
        actions={
          onAdd ? (
            <Button ref={addRef} size="sm" icon={<PlusIcon />} aria-haspopup="dialog" onClick={onAdd}>
              Add threads
            </Button>
          ) : null
        }
      />
      {page.error ? <Notice tone="danger">The threads could not be read: {page.error.message}</Notice> : null}
      {!data ? (
        page.loading ? <Text tone="muted">Loading…</Text> : null
      ) : !sessions.length ? (
        <Text tone="muted">
          {onAdd
            ? "No threads yet. Start one above, add threads you already have, or drag one onto the space in the sidebar."
            : "No threads in it."}
        </Text>
      ) : (
        <List ref={listRef} aria-label={`Threads in ${space.name}`} metaWidth="7rem">
          {sessions.map((thread) => {
            const title = threadTitle(thread);
            return (
              <ListRow
                key={thread.id}
                media={thread.mode === "agent" ? <BotIcon size={16} /> : <ChatIcon size={16} />}
                title={title}
                meta={[
                  threadState(thread, now)?.label ?? asideLabel(thread, now),
                  formatDateTime(new Date(lastActivity(thread))),
                ].filter((part) => part !== undefined)}
                onSelect={() => navigate(threadRoute(thread))}
                trailing={
                  <Menu>
                    <MenuTrigger
                      render={<IconButton size="sm" label={`Options for ${title}`} tooltip="Options" icon={<MoreHorizontalIcon />} />}
                    />
                    <MenuPopup align="end">
                      <MoveToSpaceItems
                        thread={thread}
                        heldBecause={heldBecause(thread)}
                        onMove={(target) => actions.move(thread, target)}
                      />
                    </MenuPopup>
                  </Menu>
                }
              />
            );
          })}
        </List>
      )}
      {total.current > PAGE_SIZE ? (
        <Stack direction="row" gap={2} align="center" wrap>
          <Button
            disabled={offset === 0 || page.loading}
            focusableWhenDisabled
            onClick={() => setOffset(Math.max(0, offset - PAGE_SIZE))}
          >
            Previous page
          </Button>
          {data ? <Text>{pageRangeLabel(data.offset, sessions.length, data.total_sessions)}</Text> : null}
          <Button
            disabled={!data || data.next_offset === null || page.loading}
            focusableWhenDisabled
            onClick={() => setOffset(data?.next_offset ?? offset)}
          >
            Next page
          </Button>
        </Stack>
      ) : null}
    </Stack>
  );
}
