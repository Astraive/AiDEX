import { useEffect, useRef, useState } from "react";
import { AlertDialog, EmptyState, InlineError, List, ListRow, PageHeader, formatDateTime } from "@aidex/ui/components";
import { PageFrame } from "@aidex/ui/desktop";
import {
  ArchiveIcon,
  ClockIcon,
  MoreHorizontalIcon,
  PencilIcon,
  PinIcon,
  SearchIcon,
  TrashIcon,
} from "@aidex/ui/icons";
import {
  Button,
  IconButton,
  Menu,
  MenuItem,
  MenuPopup,
  MenuSeparator,
  MenuTrigger,
  SearchField,
  SegmentedControl,
  Stack,
  Text,
} from "@aidex/ui/primitives";
import { call } from "@aidex/client/rpc";
import { toAidexError } from "@aidex/client/errors";
import type { SessionSummary } from "@aidex/client/dto/sessions";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { firstControl, useRemovalFocus } from "../../hooks/useRemovalFocus";
import { useRpc } from "../../hooks/useRpc";
import { RenameThread } from "../../layouts/sidebar/RenameThread";
import { HeldMenuItem } from "../../layouts/sidebar/ThreadItem";
import { useThreadActions } from "../../layouts/sidebar/useThreadActions";
import { isWorking, needsApproval, threadRoute, threadState, threadTitle } from "../../lib/threads";
import { Read } from "../settings/Read";
import { LockedNotice } from "../system/LockedNotice";
import { pageRangeLabel } from "./pageRange";
import { useThreadSearch, type ThreadMatch } from "./useThreadSearch";

/** Threads per page (`conversation.list` allows at most 100). */
const PAGE_SIZE = 50;

/** The creation date in the viewer's locale; empty when missing or not a valid time. */
function createdLabel(value: number | undefined): string {
  const date = value ? new Date(value) : undefined;
  return date && !Number.isNaN(date.getTime()) ? formatDateTime(date) : "";
}

const MODES = { chat: "Chat", plan: "Plan", agent: "Agent" };

const isSnoozed = (thread: SessionSummary) => (thread.snoozed_until ?? 0) > Date.now();

/**
 * What the list can be narrowed to: the parameters of `conversation.list`, and of
 * `conversation.search`, which only knows about the archive, with the rest sorted out here.
 */
const FILTERS = {
  all: { label: "All", params: {}, archived: undefined, keep: () => true, empty: "No threads yet" },
  snoozed: {
    label: "Snoozed",
    params: { archived: false, snoozed: true },
    archived: false,
    keep: isSnoozed,
    empty: "No snoozed threads",
  },
  done: {
    label: "Done",
    params: { archived: false, settled: true },
    archived: false,
    keep: (thread: SessionSummary) => thread.settled_at !== undefined,
    empty: "No threads marked as done",
  },
  archived: { label: "Archived", params: { archived: true }, archived: true, keep: () => true, empty: "No archived threads" },
};
type Filter = keyof typeof FILTERS;

/** Why a thread is not in the sidebar, and how to bring it back. */
function putAside(thread: SessionSummary) {
  const command = () => ({ id: thread.id, command_id: crypto.randomUUID() });
  if (thread.archived_at !== undefined)
    return { state: "Archived", action: "Unarchive", restore: () => call("conversation.unarchive", command()) };
  if (isSnoozed(thread))
    return {
      state: `Snoozed until ${formatDateTime(new Date(thread.snoozed_until!))}`,
      action: "Wake",
      restore: () => call("conversation.snooze", { ...command(), until: null }),
    };
  if (thread.settled_at !== undefined)
    return { state: "Done", action: "Reopen", restore: () => call("conversation.settle", { ...command(), settled: false }) };
  return undefined;
}

/**
 * Every thread of the drive, also those the sidebar leaves out: older, snoozed, done and archived
 * ones. Typing searches the titles and messages of all of them.
 */
export function AllThreadsPage() {
  const [offset, setOffset] = useState(0);
  const [filter, setFilter] = useState<Filter>("all");
  const [typed, setTyped] = useState("");
  const chosen = FILTERS[filter];
  const list = useRpc("conversation.list", { ...chosen.params, offset, limit: PAGE_SIZE });
  const search = useThreadSearch(typed, filter, chosen.archived, chosen.keep);
  const searching = typed.trim() !== "" && search.query !== "";
  const { threads, refresh } = useThreads();
  // The sidebar was read again because a thread changed, here or elsewhere.
  const { refetch: refetchList } = list;
  const { refetch: refetchSearch } = search;
  useEffect(() => {
    refetchList();
    refetchSearch();
  }, [threads.items, refetchList, refetchSearch]);
  const { navigate } = useNavigation();
  const [error, setError] = useState<string>();
  const [renaming, setRenaming] = useState<SessionSummary>();
  // The delete confirmation; a failed delete is reported inside it.
  const [deleting, setDeleting] = useState<SessionSummary>();
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState<string>();
  const page = list.data;
  useEffect(() => {
    // Deleting the last thread of the last page leaves it empty: show the new last page.
    if (page && !page.sessions.length && offset > 0)
      setOffset(Math.max(0, Math.floor((page.total_sessions - 1) / PAGE_SIZE) * PAGE_SIZE));
  }, [page, offset]);

  const items: readonly (SessionSummary | ThreadMatch)[] = searching
    ? (search.data?.matches ?? [])
    : (page?.sessions ?? []);
  const locked = searching ? search.data?.locked === true : page?.sessions.some((thread) => thread.locked) === true;

  // After a delete, focus moves to the row that took its place, else to the page title.
  const titleRef = useRef<HTMLHeadingElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const removalFocus = useRemovalFocus(
    items.map((thread) => thread.id),
    (index) => firstControl(listRef.current?.children[index]),
    () => titleRef.current,
  );
  const actions = useThreadActions(removalFocus.removed);
  const remove = async (thread: SessionSummary) => {
    setDeleteBusy(true);
    setDeleteError(undefined);
    const failure = await actions.remove(thread);
    setDeleteBusy(false);
    if (failure) setDeleteError(failure);
    else setDeleting(undefined);
  };
  const restore = (job: () => Promise<unknown>) => {
    setError(undefined);
    void job()
      .catch((caught: unknown) => setError(toAidexError(caught).message))
      .finally(refresh);
  };

  const rows = (
    <List ref={listRef} metaWidth="160px">
      {items.map((thread) => {
        const aside = putAside(thread);
        const title = threadTitle(thread);
        // Core refuses to delete a thread whose run is under way.
        const underWay = isWorking(thread)
          ? "Possible once it has stopped working."
          : needsApproval(thread)
            ? "Possible once you have answered its request."
            : undefined;
        const snippet = "snippet" in thread ? thread.snippet : undefined;
        return (
          <ListRow
            key={thread.id}
            title={title}
            subtitle={[aside?.state, thread.pinned ? "Pinned" : undefined, snippet ?? `${thread.provider_id ?? ""}/${thread.model_id ?? ""}`]
              .filter(Boolean)
              .join(" · ")}
            meta={[
              [threadState(thread, Date.now())?.label, thread.mode && MODES[thread.mode]].filter(Boolean).join(" · "),
              createdLabel(thread.created_at),
            ]}
            onSelect={() => navigate(threadRoute(thread))}
            trailing={
              <Stack direction="row" gap={2} align="center">
                {aside ? (
                  <Button variant="ghost" onClick={() => restore(aside.restore)}>
                    {aside.action}
                  </Button>
                ) : null}
                <Menu>
                  <MenuTrigger
                    render={<IconButton label={`Options for ${title}`} tooltip="Options" icon={<MoreHorizontalIcon />} />}
                  />
                  <MenuPopup align="end">
                    <MenuItem icon={<PencilIcon />} onClick={() => setRenaming(thread)}>
                      Rename
                    </MenuItem>
                    <MenuItem icon={<PinIcon />} onClick={() => actions.pin(thread, !thread.pinned)}>
                      {thread.pinned ? "Unpin" : "Pin"}
                    </MenuItem>
                    {thread.archived_at === undefined ? (
                      <HeldMenuItem heldBecause={underWay} icon={<ArchiveIcon />} onClick={() => actions.archive(thread)}>
                        Archive
                      </HeldMenuItem>
                    ) : null}
                    <MenuSeparator />
                    <HeldMenuItem
                      heldBecause={underWay}
                      icon={<TrashIcon />}
                      tone="danger"
                      onClick={() => {
                        setDeleteError(undefined);
                        setDeleting(thread);
                      }}
                    >
                      Delete
                    </HeldMenuItem>
                  </MenuPopup>
                </Menu>
              </Stack>
            }
          />
        );
      })}
    </List>
  );

  return (
    <PageFrame width="default">
      <Stack gap={5}>
        <PageHeader
          titleRef={titleRef}
          title="All threads"
          description="Every thread on the drive, also those that are archived, snoozed or done."
        />
        <Stack direction="row" gap={3} align="center" wrap>
          <SegmentedControl
            label="Show"
            options={(Object.keys(FILTERS) as Filter[]).map((value) => ({ value, label: FILTERS[value].label }))}
            value={filter}
            onValueChange={(next) => {
              setFilter(next);
              setOffset(0);
              setError(undefined);
            }}
          />
          <SearchField
            label="Search all threads"
            placeholder="Search titles and messages…"
            value={typed}
            onChange={(event) => setTyped(event.target.value)}
          />
        </Stack>
        {error ? <InlineError>{error}</InlineError> : null}
        {locked ? (
          <LockedNotice>The drive is locked, so your threads cannot be read.</LockedNotice>
        ) : searching ? (
          <Read
            query={search}
            what="your threads"
            isEmpty={(data) => data.matches.length === 0 && !data.more}
            empty={
              <EmptyState
                icon={<SearchIcon />}
                title="No threads match this search"
                description={filter === "all" ? undefined : "Choose All to search every thread."}
              />
            }
          >
            {(data) => (
              <Stack gap={3}>
                <Text tone="muted" role="status">
                  {data.matches.length === 1 ? "1 thread found" : `${data.matches.length} threads found`}
                  {data.more ? " so far" : ""}
                </Text>
                {rows}
                {data.more ? (
                  <Stack direction="row">
                    <Button variant="outline" disabled={search.loading} focusableWhenDisabled onClick={search.showMore}>
                      Search older threads
                    </Button>
                  </Stack>
                ) : null}
              </Stack>
            )}
          </Read>
        ) : (
          <Read
            query={list}
            what="your threads"
            isEmpty={(data) => data.total_sessions === 0}
            empty={<EmptyState icon={<ClockIcon />} title={chosen.empty} />}
          >
            {(data) => (
              <Stack gap={3}>
                {rows}
                <Stack direction="row" gap={2} align="center" wrap>
                  <Button
                    variant="outline"
                    disabled={offset === 0 || list.loading}
                    focusableWhenDisabled
                    onClick={() => setOffset(Math.max(0, offset - PAGE_SIZE))}
                  >
                    Previous page
                  </Button>
                  <Text>{pageRangeLabel(data.offset, data.sessions.length, data.total_sessions)}</Text>
                  <Button
                    variant="outline"
                    disabled={list.loading || data.next_offset == null}
                    focusableWhenDisabled
                    onClick={() => setOffset(data.next_offset ?? offset)}
                  >
                    Next page
                  </Button>
                </Stack>
              </Stack>
            )}
          </Read>
        )}
      </Stack>
      <RenameThread thread={renaming} onRename={actions.rename} onClose={() => setRenaming(undefined)} />
      <AlertDialog
        open={deleting !== undefined}
        title="Delete this thread?"
        description={`${deleting ? threadTitle(deleting) : "This thread"} and its history are deleted for good. Project files are kept.`}
        confirmLabel="Delete thread"
        busy={deleteBusy}
        error={deleteError}
        onConfirm={() => deleting && void remove(deleting)}
        onClose={() => setDeleting(undefined)}
        returnFocus={removalFocus.returnFocus}
      />
    </PageFrame>
  );
}
