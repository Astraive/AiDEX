"use client";

import type { ReactNode } from "react";
import { BotIcon, CheckCircleIcon, CircleIcon, LoaderIcon, StopIcon, XCircleIcon } from "../icons";
import { formatDuration, formatTokens } from "./format";
import { ToolTrace, type ToolTraceStatus } from "./ToolTrace";
import type { DisclosureProps } from "./useDisclosure";

export type SubagentStatus = "pending" | "running" | "completed" | "failed" | "cancelled";

export type Subagent = {
  id: string;
  name: string;
  status: SubagentStatus;
  /** What it was asked to do. */
  description?: string;
  /** The tool it is using now, e.g. "Reading limit.ts". */
  activity?: string;
  toolCalls?: number;
  tokens?: number;
  durationMs?: number;
};

export type SubagentListProps = DisclosureProps & {
  agents: readonly Subagent[];
  /** Makes each agent a button, e.g. to open its transcript. */
  onOpen?: (id: string) => void;
  className?: string;
};

const ICON: Record<SubagentStatus, ReactNode> = {
  pending: <CircleIcon className="text-muted-foreground" />,
  running: <LoaderIcon className="animate-spin text-info motion-reduce:animate-none" />,
  completed: <CheckCircleIcon className="text-success" />,
  failed: <XCircleIcon className="text-destructive" />,
  cancelled: <StopIcon className="text-muted-foreground" />,
};
const WORDS: Record<SubagentStatus, string> = {
  pending: "Waiting",
  running: "Working",
  completed: "Done",
  failed: "Failed",
  cancelled: "Stopped",
};

/** One status for the group: what is still going on first, then what went wrong. */
export function subagentsStatus(agents: readonly Subagent[]): ToolTraceStatus {
  const has = (status: SubagentStatus) => agents.some((agent) => agent.status === status);
  if (has("running")) return "running";
  if (has("pending")) return "pending";
  return has("failed") ? "failed" : "completed";
}

function summary(agents: readonly Subagent[]): string {
  const working = agents.filter((agent) => agent.status === "running" || agent.status === "pending").length;
  const count = (value: number) => `${value} ${value === 1 ? "agent" : "agents"}`;
  if (working === 0) return `${count(agents.length)} finished`;
  return working === agents.length ? `${count(working)} working` : `${working} of ${count(agents.length)} working`;
}

function Row({ agent }: { agent: Subagent }) {
  const facts = [
    agent.toolCalls === undefined ? "" : `${agent.toolCalls} ${agent.toolCalls === 1 ? "tool call" : "tool calls"}`,
    agent.tokens === undefined ? "" : `${formatTokens(agent.tokens)} tokens`,
    agent.durationMs === undefined ? "" : formatDuration(agent.durationMs),
  ].filter(Boolean);
  const doing = agent.status === "running" ? agent.activity : undefined;
  return (
    <>
      <span aria-hidden="true" className="mt-0.5 shrink-0 [&_svg]:size-4">
        {ICON[agent.status]}
      </span>
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="flex min-w-0 items-baseline gap-2">
          <span className="truncate font-medium text-foreground">{agent.name}</span>
          <span className={agent.status === "failed" ? "shrink-0 text-xs text-destructive" : "shrink-0 text-xs text-muted-foreground"}>
            {WORDS[agent.status]}
          </span>
        </span>
        {doing || agent.description ? <span className="truncate text-muted-foreground">{doing ?? agent.description}</span> : null}
      </span>
      {facts.length > 0 ? <span className="shrink-0 text-xs leading-5 text-muted-foreground tabular-nums">{facts.join(" · ")}</span> : null}
    </>
  );
}

/** Agents the main agent started, each with its state, what it is doing and what it used. */
export function SubagentList({ agents, onOpen, className, ...disclosure }: SubagentListProps) {
  if (agents.length === 0) return null;
  return (
    <ToolTrace className={className} icon={<BotIcon />} label={summary(agents)} status={subagentsStatus(agents)} {...disclosure}>
      <ul className="flex min-w-0 flex-col gap-0.5">
        {agents.map((agent) => (
          <li key={agent.id} className="min-w-0">
            {onOpen ? (
              <button
                type="button"
                className="flex w-full min-w-0 items-start gap-2 rounded-md px-2 py-1.5 text-left outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring/50"
                onClick={() => onOpen(agent.id)}
              >
                <Row agent={agent} />
              </button>
            ) : (
              <div className="flex min-w-0 items-start gap-2 px-2 py-1.5">
                <Row agent={agent} />
              </div>
            )}
          </li>
        ))}
      </ul>
    </ToolTrace>
  );
}
