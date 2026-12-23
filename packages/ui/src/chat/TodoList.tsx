"use client";

import { cn } from "cn";
import type { ReactNode } from "react";
import { CheckCircleIcon, CircleIcon, ClipboardCheckIcon, InfoIcon, LoaderIcon, XCircleIcon } from "../icons";
import { ToolTrace } from "./ToolTrace";
import type { DisclosureProps } from "./useDisclosure";

export type TodoStatus = "pending" | "in_progress" | "completed" | "blocked" | "abandoned";
export type Todo = { text: string; status: TodoStatus };
export type TodoPhase = { name?: string; items: readonly Todo[] };

export type TodoListProps = DisclosureProps & {
  phases: readonly TodoPhase[];
  className?: string;
};

const STATUS: Record<TodoStatus, { icon: ReactNode; words: string; tone: string; text?: string }> = {
  pending: { icon: <CircleIcon />, words: "to do", tone: "text-muted-foreground" },
  in_progress: {
    icon: <LoaderIcon className="animate-spin motion-reduce:animate-none" />,
    words: "in progress",
    tone: "text-info",
    text: "font-medium",
  },
  completed: { icon: <CheckCircleIcon />, words: "done", tone: "text-success", text: "text-muted-foreground" },
  blocked: { icon: <InfoIcon />, words: "blocked", tone: "text-warning" },
  abandoned: { icon: <XCircleIcon />, words: "dropped", tone: "text-muted-foreground", text: "text-muted-foreground line-through" },
};

/** Counts for the header. Dropped items no longer belong to the work. */
export function todoProgress(phases: readonly TodoPhase[]): { done: number; total: number; current?: string } {
  const items = phases.flatMap((phase) => phase.items).filter((item) => item.status !== "abandoned");
  return {
    done: items.filter((item) => item.status === "completed").length,
    total: items.length,
    current: items.find((item) => item.status === "in_progress")?.text,
  };
}

/** The agent's task list: "3 of 7 tasks done" with the task at hand, opening to every task by phase. */
export function TodoList({ phases, className, ...disclosure }: TodoListProps) {
  const { done, total, current } = todoProgress(phases);
  if (phases.every((phase) => phase.items.length === 0)) return null;
  return (
    <ToolTrace
      className={className}
      icon={<ClipboardCheckIcon />}
      label={`${done} of ${total} ${total === 1 ? "task" : "tasks"} done`}
      secondary={current}
      {...disclosure}
    >
      <div className="flex flex-col gap-3">
        {phases.map((phase, index) =>
          phase.items.length === 0 ? null : (
            <div key={index} role="group" aria-label={phase.name ?? "Tasks"}>
              {phase.name ? <p className="mb-1 text-xs font-medium text-muted-foreground">{phase.name}</p> : null}
              <ul className="flex flex-col gap-1">
                {phase.items.map((item, position) => {
                  const status = STATUS[item.status];
                  return (
                    <li key={position} className="flex min-w-0 items-start gap-2 leading-5 text-foreground">
                      <span aria-hidden="true" className={cn("mt-0.5 shrink-0 [&_svg]:size-4", status.tone)}>
                        {status.icon}
                      </span>
                      <span className={cn("min-w-0 wrap-anywhere", status.text)}>
                        {item.text}
                        <span className={item.status === "blocked" ? "text-warning" : "sr-only"}> ({status.words})</span>
                      </span>
                    </li>
                  );
                })}
              </ul>
            </div>
          ),
        )}
      </div>
    </ToolTrace>
  );
}
