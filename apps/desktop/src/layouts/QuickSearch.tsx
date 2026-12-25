import { useState, type Ref } from "react";
import { CommandPalette, Notice, type CommandMenuItem, type CommandMenuSection } from "@aidex/ui/components";
import { BotIcon, ChatIcon, FolderIcon } from "@aidex/ui/icons";
import { commands, settingsSections } from "../app/features";
import { useRpc } from "../hooks/useRpc";
import { threadRoute, threadTitle } from "../lib/threads";
import { useShell, type Shell } from "./shell";

/** Pages and actions of every feature, found by name. */
const actions = [
  ...commands.map(({ id, label, Icon, run }) => ({ id: `command:${id}`, label, Icon, run, words: label })),
  ...settingsSections.map(({ id, label, group, Icon, route }) => ({
    id: `settings:${id}`,
    label,
    Icon,
    run: ({ navigate }: Shell) => navigate(route),
    words: `Settings ${group} ${label}`,
  })),
];

export function QuickSearch({
  open,
  onClose,
  inputRef,
}: {
  open: boolean;
  onClose: () => void;
  inputRef: Ref<HTMLInputElement>;
}) {
  const [query, setQuery] = useState("");
  const shell = useShell();
  const sessions = useRpc("conversation.list", undefined, { enabled: open });
  const workspaces = useRpc("workspace.list", undefined, { enabled: open });
  const needle = query.trim().toLowerCase();
  const matchingSessions = (sessions.data?.sessions ?? [])
    .filter(
      (session) =>
        !session.locked &&
        (!needle ||
          `${session.title ?? ""} ${session.mode ?? ""}`
            .toLowerCase()
            .includes(needle)),
    )
    .slice(0, 8);
  const matchingProjects = (workspaces.data?.workspaces ?? [])
    .filter(
      (workspace) =>
        !needle ||
        `${workspace.name} ${workspace.path}`.toLowerCase().includes(needle),
    )
    .slice(0, 8);

  // Offered once something was typed, below the threads and projects it found.
  // One named so comes before one that only belongs to what was typed.
  const named = ({ label }: { label: string }) => label.toLowerCase().includes(needle);
  const matchingActions = !needle
    ? []
    : actions
        .filter(({ words }) => words.toLowerCase().includes(needle))
        .sort((a, b) => Number(named(b)) - Number(named(a)))
        .slice(0, 8);

  // What each result does, by its row id.
  const picks = new Map<string, () => void>(matchingActions.map(({ id, run }) => [id, () => run(shell)]));
  const sections: CommandMenuSection[] = [
    {
      id: "conversations",
      label: "Threads",
      items: matchingSessions.map((session): CommandMenuItem => {
        const agent = session.mode === "agent";
        const id = `session:${session.id}`;
        picks.set(id, () => shell.navigate(threadRoute(session)));
        return {
          id,
          title: threadTitle(session),
          icon: agent ? <BotIcon /> : <ChatIcon />,
          badge: session.archived_at === undefined ? (session.mode ?? "chat") : "archived",
        };
      }),
    },
    {
      id: "projects",
      label: "Projects",
      items: matchingProjects.map((workspace): CommandMenuItem => {
        const id = `workspace:${workspace.id}`;
        picks.set(id, () => shell.navigate({ page: "workspace", id: workspace.id }));
        const { availability } = workspace;
        const unavailable = availability.state !== "available";
        return {
          id,
          title: workspace.name,
          description: workspace.path,
          icon: <FolderIcon />,
          badge: unavailable ? { label: "Unavailable", tone: "warning" } : undefined,
          // The reason is not shown in the row; a cut-off path shows in the tooltip by itself.
          tooltip:
            availability.state === "unavailable"
              ? `${workspace.path} — ${availability.reason}`
              : undefined,
        };
      }),
    },
    {
      id: "actions",
      label: "Go to",
      items: matchingActions.map(({ id, label, Icon }): CommandMenuItem => ({
        id,
        title: label,
        icon: <Icon />,
        badge: id.startsWith("settings:") ? "settings" : undefined,
      })),
    },
  ];

  const close = () => {
    onClose();
    setQuery("");
  };

  return (
    <CommandPalette
      open={open}
      onClose={close}
      label="Search"
      inputLabel="Search threads, projects and settings"
      placeholder="Thread, project or setting…"
      inputRef={inputRef}
      query={query}
      onQueryChange={setQuery}
      sections={sections}
      // A list that could not be read must not look like one with nothing in it.
      emptyText={sessions.error || workspaces.error ? "Search is unavailable right now." : undefined}
      loading={sessions.loading || workspaces.loading}
      notice={
        sessions.error || workspaces.error ? (
          <Notice tone="danger">
            {sessions.error?.message ?? workspaces.error?.message}
          </Notice>
        ) : undefined
      }
      onSelect={(item) => {
        close();
        picks.get(item.id)?.();
      }}
    />
  );
}
