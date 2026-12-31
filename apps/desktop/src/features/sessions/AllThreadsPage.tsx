import { useEffect, useRef, useState } from "react";
import {
  Dialog,
  List,
  ListRow,
  Notice,
  PageHeader,
  formatDateTime,
} from "@aidex/ui/components";
import { PageFrame } from "@aidex/ui/desktop";
import { PinIcon, TrashIcon } from "@aidex/ui/icons";
import {
  Button,
  IconButton,
  SearchField,
  SegmentedControl,
  Stack,
  Text,
} from "@aidex/ui/primitives";
import { call } from "@aidex/client/rpc";
import { toAidexError } from "@aidex/client/errors";
import type { SessionSummary } from "@aidex/client/dto/sessions";
import { readEmpty } from "../../hooks/emptyRead";
import { useRpc } from "../../hooks/useRpc";
import { firstControl, useRemovalFocus } from "../../hooks/useRemovalFocus";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { threadRoute, threadState, threadTitle } from "../../lib/threads";
import { CoreStatusNotice } from "../system/CoreStatusNotice";
import { pageRangeLabel } from "./pageRange";

/** Threads per page (`conversation.list` allows at most 100). */
const PAGE_SIZE = 50;

/** The creation date in the viewer's locale; empty when missing or not a valid time. */
function createdLabel(value: number | undefined): string {
  const date = value ? new Date(value) : undefined;
  return date && !Number.isNaN(date.getTime()) ? formatDateTime(date) : "";
}

const MODES = { chat: "Chat", plan: "Plan", agent: "Agent" };

/** What the list can be narrowed to, and the parameters of `conversation.list` for it. */
const FILTERS = {
  all: { label: "All", params: {}, empty: "No threads yet." },
  snoozed: { label: "Snoozed", params: { archived: false, snoozed: true }, empty: "No snoozed threads." },
  done: { label: "Done", params: { archived: false, settled: true }, empty: "No threads marked as done." },
  archived: { label: "Archived", params: { archived: true }, empty: "No archived threads." },
} as const;
type Filter = keyof typeof FILTERS;

/** Why a thread is not in the sidebar, and how to bring it back. */
function putAside(thread: SessionSummary, now: number) {
  const command = { id: thread.id, command_id: crypto.randomUUID() };
  if (thread.archived_at !== undefined)
    return { state: "Archived", action: "Unarchive", restore: () => call("conversation.unarchive", command) };
  if (thread.snoozed_until !== undefined && thread.snoozed_until > now)
    return {
      state: `Snoozed until ${formatDateTime(new Date(thread.snoozed_until))}`,
      action: "Wake",
      restore: () => call("conversation.snooze", { ...command, until: null }),
    };
  if (thread.settled_at !== undefined)
    return { state: "Done", action: "Reopen", restore: () => call("conversation.settle", { ...command, settled: false }) };
  return undefined;
}

/** Every thread of the drive, also those the sidebar leaves out: older, snoozed, done and archived ones. */
export function AllThreadsPage() {
  const [offset, setOffset] = useState(0);
  const [filter, setFilter] = useState<Filter>("all");
  const sessions = useRpc("conversation.list", { ...FILTERS[filter].params, offset, limit: PAGE_SIZE });
  const { threads, refresh } = useThreads();
  // The sidebar was read again because a thread changed, here or elsewhere.
  const { refetch } = sessions;
  useEffect(refetch, [threads.items, refetch]);
  const { navigate } = useNavigation();
  const [query, setQuery] = useState("");
  const [error, setError] = useState<string>();
  // The delete confirmation; a failed delete is reported inside it.
  const [deleting, setDeleting] = useState<SessionSummary>();
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState<string>();
  const page = sessions.data;
  useEffect(() => {
    // Deleting the last session of the last page leaves it empty: show the new last page.
    if (page && !page.sessions.length && offset > 0)
      setOffset(
        Math.max(
          0,
          Math.floor((page.total_sessions - 1) / PAGE_SIZE) * PAGE_SIZE,
        ),
      );
  }, [page, offset]);
  const items = (page?.sessions ?? []).filter((session) =>
    `${session.title ?? ""} ${session.id}`
      .toLowerCase()
      .includes(query.toLowerCase()),
  );
  // After a delete, focus moves to the row that took its place, else to the page title.
  const titleRef = useRef<HTMLHeadingElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const removalFocus = useRemovalFocus(
    items.map((session) => session.id),
    (index) => firstControl(listRef.current?.children[index]),
    () => titleRef.current,
  );
  const remove = async (session: SessionSummary) => {
    setDeleteBusy(true);
    setDeleteError(undefined);
    try {
      await call("conversation.delete", { id: session.id });
      removalFocus.removed(session.id);
      setDeleting(undefined);
      sessions.refetch();
      refresh();
    } catch (caught) {
      setDeleteError(toAidexError(caught).message);
    } finally {
      setDeleteBusy(false);
    }
  };
  const closeDelete = () => {
    if (deleteBusy) return;
    setDeleting(undefined);
    setDeleteError(undefined);
  };
  const now = Date.now();
  return (
    <PageFrame width="default">
      <Stack gap={5}>
        <PageHeader
          titleRef={titleRef}
          title="All threads"
          description="Every thread on the drive, also those that are archived, snoozed or done."
        />
        <CoreStatusNotice requires="daemon" />
        <Stack direction="row" gap={3} align="center" wrap>
          <SegmentedControl
            label="Show"
            options={(Object.keys(FILTERS) as Filter[]).map((value) => ({ value, label: FILTERS[value].label }))}
            value={filter}
            onValueChange={(next) => {
              setFilter(next);
              setOffset(0);
            }}
          />
          <SearchField
            label="Search this page of threads"
            placeholder="Search this page…"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
        </Stack>
        {(error || sessions.error) && (
          <Notice tone="danger">{error ?? sessions.error?.message}</Notice>
        )}
        {/* Two meta columns, the state and then the date, each wide enough for a date on one line (as in Agents). */}
        <List ref={listRef} metaWidth="160px">
          {items.map((session) => {
            const aside = putAside(session, now);
            return (
              <ListRow
                key={session.id}
                title={session.locked ? "Locked thread" : threadTitle(session)}
                subtitle={
                  session.locked
                    ? "Unlock the drive to read this thread."
                    : [aside?.state, `${session.provider_id ?? ""}/${session.model_id ?? ""}`].filter(Boolean).join(" · ")
                }
                meta={[
                  [threadState(session, now)?.label, session.mode && MODES[session.mode]].filter(Boolean).join(" · "),
                  createdLabel(session.created_at),
                ]}
                onSelect={() => navigate(threadRoute(session))}
                trailing={
                  <Stack direction="row" gap={2} align="center">
                    {aside && (
                      <Button
                        variant="ghost"
                        onClick={() =>
                          void aside
                            .restore()
                            .then(refresh)
                            .catch((caught) => setError(toAidexError(caught).message))
                        }
                      >
                        {aside.action}
                      </Button>
                    )}
                    {/* One fixed-size toggle, so pinned and unpinned rows keep the same columns. */}
                    <IconButton
                      label={session.pinned ? "Unpin" : "Pin"}
                      icon={<PinIcon />}
                      selected={!!session.pinned}
                      disabled={session.locked}
                      onClick={() =>
                        void call("conversation.pin", {
                          id: session.id,
                          pinned: !session.pinned,
                          command_id: crypto.randomUUID(),
                        })
                          .then(refresh)
                          .catch((caught) =>
                            setError(toAidexError(caught).message),
                          )
                      }
                    />
                    <Button
                      variant="ghost"
                      aria-haspopup="dialog"
                      onClick={() => {
                        setDeleteError(undefined);
                        setDeleting(session);
                      }}
                    >
                      Delete
                    </Button>
                  </Stack>
                }
              />
            );
          })}
        </List>
        {page && (
          <Stack direction="row" gap={2} align="center" wrap>
            <Button
              variant="outline"
              disabled={offset === 0 || sessions.loading}
              onClick={() => setOffset(Math.max(0, offset - PAGE_SIZE))}
            >
              Previous page
            </Button>
            <Text>
              {pageRangeLabel(
                page.offset,
                page.sessions.length,
                page.total_sessions,
              )}
            </Text>
            <Button
              variant="outline"
              disabled={sessions.loading || page.next_offset == null}
              onClick={() => setOffset(page.next_offset ?? offset)}
            >
              Next page
            </Button>
          </Stack>
        )}
        {readEmpty(sessions, () => items) && (
          <Text tone="muted">
            {query ? "No threads match this search." : FILTERS[filter].empty}
          </Text>
        )}
      </Stack>
      <Dialog
        open={deleting !== undefined}
        title="Delete this thread?"
        description={`${deleting?.title || (deleting?.locked ? "This locked thread" : "This thread")} and its history are deleted for good. Project files are kept.`}
        onClose={closeDelete}
        returnFocus={removalFocus.returnFocus}
      >
        <Stack gap={4}>
          {deleteError && (
            <Notice tone="danger" role="alert">
              {deleteError}
            </Notice>
          )}
          <Stack direction="row" gap={2} justify="end">
            <Button variant="ghost" disabled={deleteBusy} onClick={closeDelete}>
              Cancel
            </Button>
            <Button
              variant="primary"
              icon={<TrashIcon />}
              disabled={deleteBusy || !deleting}
              focusableWhenDisabled={deleteBusy}
              onClick={() => deleting && void remove(deleting)}
            >
              {deleteBusy ? "Deleting…" : "Delete thread"}
            </Button>
          </Stack>
        </Stack>
      </Dialog>
    </PageFrame>
  );
}
