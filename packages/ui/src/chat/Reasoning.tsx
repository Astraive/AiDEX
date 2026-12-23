"use client";

import type { ComponentPropsWithRef } from "react";
import { Markdown } from "../components/content/Markdown";
import { LightbulbIcon } from "../icons";
import { formatDuration } from "./format";
import { ToolTrace } from "./ToolTrace";
import type { DisclosureProps } from "./useDisclosure";

export type ReasoningProps = Omit<ComponentPropsWithRef<"div">, "children"> &
  DisclosureProps & {
    /** The model's thinking as markdown. Empty while the model has not said anything yet. */
    source: string;
    streaming?: boolean;
    /** How long it took, once known. */
    durationMs?: number;
    onOpenLink?: (url: string) => void;
  };

/** The model's thinking: one line, closed unless opened, so it never pushes the answer around. */
export function Reasoning({ source, streaming = false, durationMs, onOpenLink, ...props }: ReasoningProps) {
  const label = streaming ? "Thinking" : durationMs === undefined ? "Thought" : `Thought for ${formatDuration(durationMs)}`;
  return (
    <ToolTrace icon={<LightbulbIcon />} label={label} status={streaming ? "running" : "completed"} {...props}>
      {source.trim() ? <Markdown source={source} onOpenLink={onOpenLink} /> : null}
    </ToolTrace>
  );
}
