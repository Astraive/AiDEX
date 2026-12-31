import { useState, type ComponentType, type RefObject } from "react";
import { ErrorKind } from "@aidex/client/errors";
import { CommandPalette, Notice, type CommandMenuItem, type CommandMenuSection } from "@aidex/ui/components";
import {
  BotIcon,
  ChatIcon,
  CpuIcon,
  FolderIcon,
  LayersIcon,
  PanelLeftIcon,
  PanelRightIcon,
  SettingsIcon,
  type IconProps,
} from "@aidex/ui/icons";
import { Button, Stack, Text } from "@aidex/ui/primitives";
import { commands, settingsSections } from "../../app/features";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { useCommandLabel } from "../../hooks/useKeybindings";
import { useRpc } from "../../hooks/useRpc";
import { keyCommands, type CommandId } from "../../lib/shortcuts";
import { lastActivity, threadRoute, threadTitle } from "../../lib/threads";
import { matchGroups, parseQuery, type Entry, type Group } from "./search";
import { useMessageSearch } from "./useMessageSearch";

/** A row and what picking it does. */
type Result = Entry & { item: CommandMenuItem; run: () => void };

const LIMIT = 8;
/** Listed of each kind before anything was typed; every action is. */
const RECENT = 5;

const icons: Partial<Record<CommandId, ComponentType<IconProps>>> = {
  ...Object.fromEntries(commands.map(({ id, Icon }) => [id, Icon])),
  sidebar: PanelLeftIcon,
  panel: PanelRightIcon,
  settings: SettingsIcon,
  providers: CpuIcon,
};

const result = (item: CommandMenuItem, run: () => void, words?: string): Result => ({
  id: item.id,
  title: item.title,
  words,
  item,
  run,
});

type Props = {
  open: boolean;
  onClose: () => void;
  inputRef: RefObject<HTMLInputElement | null>;
  /** What each command does here and now; one without a handler is not offered. */
  handlers: Partial<Record<CommandId, () => void>>;
  /** Shows a space in the sidebar, for one that has no thread to open. */
  onShowSpace: (id: string) => void;
};

/** Mod+K: actions, threads, projects, spaces and settings, found by name or by what was said. */
export function Palette({ open, onClose, inputRef, handlers, onShowSpace }: Props) {
  const [query, setQuery] = useState("");
  const { navigate } = useNavigation();
  const { spaces, groups } = useThreads();
  const keyLabel = useCommandLabel();
  const sessions = useRpc("conversation.list", undefined, { enabled: open });
  const workspaces = useRpc("workspace.list", undefined, { enabled: open });
  const { actionsOnly, needle } = parseQuery(query);
  const messages = useMessageSearch(open && !actionsOnly ? needle : "");

  const actions: Result[] = keyCommands.flatMap(({ id, label }) => {
    const run = handlers[id];
    if (id === "search" || !run) return [];
    const Icon = icons[id];
    return [result({ id: `command:${id}`, title: label, icon: Icon && <Icon />, badge: keyLabel(id) }, run)];
  });

  const threads: Result[] = [...(sessions.data?.sessions ?? [])]
    .filter((session) => !session.locked)
    .sort((a, b) => lastActivity(b) - lastActivity(a))
    .map((session) =>
      result(
        {
          id: `session:${session.id}`,
          title: threadTitle(session),
          icon: session.mode === "agent" ? <BotIcon /> : <ChatIcon />,
          badge: session.archived_at === undefined ? (session.mode ?? "chat") : "archived",
        },
        () => navigate(threadRoute(session)),
        session.mode,
      ),
    );

  const projects: Result[] = (workspaces.data?.workspaces ?? []).map((workspace) => {
    const { availability } = workspace;
    const unavailable = availability.state !== "available";
    return result(
      {
        id: `workspace:${workspace.id}`,
        title: workspace.name,
        description: workspace.path,
        icon: <FolderIcon />,
        badge: unavailable ? { label: "Unavailable", tone: "warning" } : undefined,
        // The reason is not shown in the row; a cut-off path shows in the tooltip by itself.
        tooltip:
          availability.state === "unavailable" ? `${workspace.path} — ${availability.reason}` : undefined,
      },
      () => navigate({ page: "workspace", id: workspace.id }),
      workspace.path,
    );
  });

  const spaceResults: Result[] = (spaces.items ?? []).map(({ id, name }) => {
    const [latest] = groups.spaces.get(id) ?? [];
    return result(
      { id: `space:${id}`, title: name, icon: <LayersIcon />, badge: "space" },
      () => (latest ? navigate(threadRoute(latest)) : onShowSpace(id)),
    );
  });

  const settings: Result[] = settingsSections.map(({ id, label, group, Icon, route }) =>
    result(
      { id: `settings:${id}`, title: label, icon: <Icon />, badge: "settings" },
      () => navigate(route),
      `Settings ${group} ${label}`,
    ),
  );

  const actionGroup: Group<Result> = { id: "actions", label: "Actions", entries: actions };
  const everything: Group<Result>[] = [
    { id: "conversations", label: "Threads", entries: threads },
    { id: "projects", label: "Projects", entries: projects },
    { id: "spaces", label: "Spaces", entries: spaceResults },
    actionGroup,
    { id: "settings", label: "Settings", entries: settings },
  ];
  let found: Group<Result>[];
  if (actionsOnly) found = matchGroups([actionGroup], needle, actions.length);
  else if (needle) found = matchGroups(everything, needle, LIMIT);
  else
    found = [
      ...matchGroups([actionGroup], "", actions.length),
      ...matchGroups(everything.filter(({ id }) => id !== "actions" && id !== "settings"), "", RECENT),
    ];

  // What was said comes last and arrives later, so that it never moves the row Enter would open.
  const listed = new Set(found.flatMap(({ entries }) => entries.map(({ id }) => id)));
  const said: Result[] = messages.matches
    .filter(({ id }) => !listed.has(`session:${id}`))
    .map((match) =>
      result(
        {
          id: `session:${match.id}`,
          title: threadTitle(match),
          description: match.snippet,
          icon: match.mode === "agent" ? <BotIcon /> : <ChatIcon />,
          badge: match.archived_at === undefined ? (match.mode ?? "chat") : "archived",
        },
        () => navigate(threadRoute(match)),
      ),
    );
  if (said.length) found = [...found, { id: "messages", label: "Found in messages", entries: said }];

  const runs = new Map(found.flatMap(({ entries }) => entries.map(({ id, run }) => [id, run] as const)));
  const sections: CommandMenuSection[] = found.map(({ id, label, entries }) => ({
    id,
    label,
    items: entries.map(({ item }) => item),
  }));

  const close = () => {
    onClose();
    setQuery("");
  };
  // A list that could not be read must not look like one with nothing in it.
  const listError = sessions.error ?? workspaces.error ?? spaces.error;
  // A locked drive refuses some of the lists too. That it is locked says it, from the start and calmly.
  const isLocked =
    messages.locked || [sessions.error, workspaces.error, spaces.error].some((error) => error?.kind === ErrorKind.vaultLocked);
  // Nor must messages that were not all searched.
  const unsearched = isLocked
    ? "The drive is locked. Unlock it to search threads."
    : messages.stopped
      ? "Search stopped before every thread was read."
      : undefined;
  const empty = sections.every(({ items }) => !items.length);
  const failed = isLocked ? null : listError;

  return (
    <CommandPalette
      open={open}
      onClose={close}
      label="Search"
      inputLabel="Search threads, projects and settings"
      placeholder="Search, or type > for actions"
      inputRef={inputRef}
      query={query}
      onQueryChange={setQuery}
      sections={sections}
      emptyText={failed ? "Search is unavailable right now." : unsearched}
      loading={sessions.loading || workspaces.loading || messages.searching}
      loadingText="Searching…"
      notice={
        failed ? (
          <Notice tone="danger">{failed.message}</Notice>
        ) : messages.error ? (
          <Notice tone="warning">{`Messages could not be searched. ${messages.error.message}`}</Notice>
        ) : unsearched && !empty ? (
          // Without rows the list itself says it.
          <Notice>{unsearched}</Notice>
        ) : undefined
      }
      footer={
        messages.searching ? (
          <Stack direction="row" gap={3} align="center">
            <Text as="span" variant="label" tone="muted">
              Searching messages…
            </Text>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                messages.stop();
                // This button is gone with the search, so the focus goes back to the field.
                inputRef.current?.focus();
              }}
            >
              Stop
            </Button>
          </Stack>
        ) : undefined
      }
      onSelect={(item) => {
        close();
        runs.get(item.id)?.();
      }}
    />
  );
}
