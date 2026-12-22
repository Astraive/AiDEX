import { useRef, useState } from "react";
import { Dialog, InlineCode, KeyValueList, List, ListRow, MediaItem, Notice, SectionHeader, formatDateTime } from "@aidex/ui/components";
import { BrandIcon, PencilIcon, PlayIcon, RefreshIcon, StopIcon, TrashIcon } from "@aidex/ui/icons";
import { Badge, Button, Stack, StatusIndicator, Text } from "@aidex/ui/primitives";
import { call } from "@aidex/client/rpc";
import type { McpServer, McpToolSummary } from "@aidex/client/dto/mcp";
import type { Workspace } from "@aidex/client/dto/workspace";
import { useAction, useExtensionsQuery } from "../data";
import { McpLogs } from "./McpLogs";
import { McpSecrets } from "./McpSecrets";
import { STARTING_POLL_MS, serverControls, unlessStopped, type ServerChange } from "./mcpLifecycle";
import { canStart, serverBrand, sourceText, statusLabels, transportLabels } from "./mcpLabels";

type Props = {
  server: McpServer;
  workspaces: readonly Workspace[];
  onEdit: (server: McpServer) => void;
  onRemoved: () => void;
};

const startMethods = { start: "mcp.start", restart: "mcp.restart" } as const;

function dateText(value: string | undefined): string | null {
  if (!value) return null;
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? null : formatDateTime(date);
}

type LoadedTools = { list: McpToolSummary[]; truncated: boolean; notes: string[] };

/** What a loaded tool list belongs to: one run of one configuration. */
type ServerRun = { config: string; status: McpServer["status"]; startedAt: string | undefined };

/**
 * The configuration changed, or the run that was running stopped, failed, began restarting, or was
 * replaced by another process, so the tools it listed are gone. A server still starting has no run
 * yet, which keeps the answer of "Start and list tools".
 */
function replacedRun(before: ServerRun, after: ServerRun): boolean {
  if (before.config !== after.config) return true;
  return before.status === "running" && (after.status !== "running" || after.startedAt !== before.startedAt);
}

/** The selected server: status and lifecycle actions, facts, tools, secrets, and its log. */
export function McpServerDetail({ server, workspaces, onEdit, onRemoved }: Props) {
  const action = useAction();
  // Stop has a state of its own: it must work while a start is still in flight.
  const stopAction = useAction();
  const stopsSent = useRef(0);
  const [tools, setTools] = useState<LoadedTools | null>(null);
  const [confirmingRemove, setConfirmingRemove] = useState(false);
  const status = statusLabels[server.status];
  const live = server.status === "running" || server.status === "starting";
  const controls = serverControls({
    status: server.status,
    busy: action.busy as ServerChange | null,
    stopping: stopAction.busy !== null,
  });
  // Every view of the list shares this read, so "Starting" shows while the start's own call waits.
  useExtensionsQuery("mcp.list", undefined, { enabled: controls.startSent, pollMs: STARTING_POLL_MS });
  // `mcp.tools` answers for the run it listed. An edit (which stops the server), a stop or failure, or a
  // restart elsewhere drops it, so the list falls back to what `mcp.list` reports now.
  const run: ServerRun = { config: JSON.stringify(server.config), status: server.status, startedAt: server.started_at };
  const [seenRun, setSeenRun] = useState(run);
  if (seenRun.config !== run.config || seenRun.status !== run.status || seenRun.startedAt !== run.startedAt) {
    setSeenRun(run);
    if (replacedRun(seenRun, run)) setTools(null);
  }
  const shownTools = tools?.list ?? server.tools;
  const autoApproved = new Set(server.config.auto_approve_tools);
  const fromPlugin = server.source === "plugin";
  const started = dateText(server.started_at);
  const workspaceNames = server.config.workspaces.map(
    (id) => workspaces.find((workspace) => workspace.id === id)?.name ?? id,
  );

  /** Sends a call that starts the server; a stop sent meanwhile ends it without an error. */
  const send = <T,>(change: ServerChange, job: () => Promise<T>) => {
    stopAction.clearError();
    return action.run(change, () => unlessStopped(() => stopsSent.current, job));
  };

  // Start, Stop, and Restart all replace the running instance, and with it the tools it listed.
  const start = (verb: keyof typeof startMethods) => {
    setTools(null);
    void send(verb, () => call(startMethods[verb], { id: server.id }));
  };

  const stop = () => {
    setTools(null);
    action.clearError();
    stopsSent.current += 1;
    void stopAction.run("stop", () => call("mcp.stop", { id: server.id }));
  };

  const loadTools = async () => {
    const result = await send("tools", () => call("mcp.tools", { id: server.id }));
    if (result) setTools({ list: result.tools, truncated: result.truncated, notes: result.notes });
  };

  const remove = async () => {
    const removed = await action.run("remove", () => call("mcp.remove", { id: server.id }));
    if (!removed) return;
    setConfirmingRemove(false);
    onRemoved();
  };

  return (
    <section aria-label={server.name}>
      <Stack gap={5}>
        <MediaItem
          titleLevel={2}
          media={<BrandIcon brand={serverBrand(server)} monogramLabel={server.name} size={32} aria-hidden />}
          title={server.name}
          description={transportLabels[server.config.transport]}
          trailing={<StatusIndicator tone={status.tone} label={status.label} />}
        />
        <Stack direction="row" gap={2} wrap>
          {controls.offersRestart ? (
            <Button variant="outline" icon={<RefreshIcon />} disabled={controls.othersDisabled} onClick={() => start("restart")}>
              Restart
            </Button>
          ) : (
            <Button
              variant="primary"
              icon={<PlayIcon />}
              disabled={!canStart(server) || controls.othersDisabled}
              onClick={() => start(server.status === "failed" ? "restart" : "start")}
            >
              {action.busy === "start" || action.busy === "restart" ? "Starting…" : "Start"}
            </Button>
          )}
          {controls.offersStop ? (
            <Button variant="outline" icon={<StopIcon />} disabled={controls.stopDisabled} onClick={stop}>
              Stop
            </Button>
          ) : null}
          <Button variant="ghost" icon={<PencilIcon />} onClick={() => onEdit(server)}>
            Edit configuration
          </Button>
          {fromPlugin ? null : (
            <Button variant="ghost" icon={<TrashIcon />} onClick={() => setConfirmingRemove(true)}>
              Remove
            </Button>
          )}
        </Stack>
        {(stopAction.error ?? action.error) && !confirmingRemove ? (
          <Notice tone="danger" role="alert">
            {stopAction.error ?? action.error}
          </Notice>
        ) : null}
        {!server.enabled ? (
          <Notice tone="info">
            This server is off. Turn it on in the list to start it and offer its tools to agents in Agent mode.
          </Notice>
        ) : server.status === "needs_auth" ? (
          <Notice tone="warning">The server asked for credentials. Store its secrets below, then start it again.</Notice>
        ) : server.error ? (
          <Notice tone="danger" variant="banner">
            {server.error.message}
          </Notice>
        ) : null}
        <KeyValueList
          items={[
            {
              label: server.config.transport === "http" ? "URL" : "Command",
              value: <InlineCode>{server.endpoint}</InlineCode>,
            },
            { label: "Source", value: sourceText(server, workspaces) },
            { label: "Workspaces", value: workspaceNames.length > 0 ? workspaceNames.join(", ") : "All workspaces" },
            ...(server.server
              ? [
                  {
                    label: "Server",
                    value: `${server.server.name} ${server.server.version} · MCP ${server.server.protocol_version}`,
                  },
                ]
              : []),
            ...(started && live ? [{ label: "Started", value: started }] : []),
          ]}
        />
        {fromPlugin ? (
          <Text tone="muted">
            This server comes from the {server.source_owner} plugin. Disabling or uninstalling the plugin removes it.
          </Text>
        ) : null}
        <Stack gap={3}>
          <SectionHeader
            level={3}
            title="Tools"
            meta={live || tools ? `${tools?.list.length ?? server.tool_count}` : undefined}
            actions={
              <Button
                variant="ghost"
                icon={<RefreshIcon />}
                disabled={!server.enabled || controls.othersDisabled}
                onClick={() => void loadTools()}
              >
                {action.busy === "tools" ? "Listing…" : live ? "Refresh tools" : "Start and list tools"}
              </Button>
            }
          />
          {shownTools.length > 0 ? (
            <List>
              {shownTools.map((tool) => (
                <ListRow
                  key={tool.name}
                  title={<InlineCode>{tool.name}</InlineCode>}
                  subtitle={tool.description || undefined}
                  meta={
                    autoApproved.has(tool.name)
                      ? [
                          <Badge key="approval" tone="neutral" size="sm">
                            Runs without asking
                          </Badge>,
                        ]
                      : undefined
                  }
                />
              ))}
            </List>
          ) : (
            <Text tone="muted">
              {live ? "The server offers no tools." : "Tools are listed while the server runs."}
            </Text>
          )}
          {tools?.truncated ? <Text tone="muted">More tools exist than fit in this list.</Text> : null}
          {tools?.notes.map((note) => (
            <Text key={note} tone="muted">
              {note}
            </Text>
          ))}
        </Stack>
        <McpSecrets server={server} />
        <McpLogs server={server} />
      </Stack>
      <Dialog
        open={confirmingRemove}
        title={`Remove ${server.name}?`}
        description="AiDEX stops the server and deletes its configuration file. Vault secrets it used stay in the vault."
        onClose={() => {
          setConfirmingRemove(false);
          action.clearError();
        }}
      >
        <Stack gap={4}>
          {action.error ? (
            <Notice tone="danger" role="alert">
              {action.error}
            </Notice>
          ) : null}
          <Stack direction="row" gap={2} justify="end">
            <Button variant="ghost" onClick={() => setConfirmingRemove(false)}>
              Cancel
            </Button>
            <Button variant="primary" icon={<TrashIcon />} disabled={action.busy !== null} onClick={() => void remove()}>
              {action.busy === "remove" ? "Removing…" : "Remove server"}
            </Button>
          </Stack>
        </Stack>
      </Dialog>
    </section>
  );
}
