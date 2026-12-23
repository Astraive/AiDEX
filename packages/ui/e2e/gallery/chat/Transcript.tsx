import { useCallback, useEffect, useRef, useState } from "react";
import { Markdown, Message, MessageScroller, Reasoning, ToolTrace, TraceGroup, TraceOutput } from "../../../src/chat";
import { FileIcon, PencilIcon, SearchIcon, TerminalIcon } from "../../../src/icons";
import { Button, Stack, Text } from "../../../src/primitives";
import { arriving, rowAt, rows, type Row } from "./script";

const START = 2000;
const PAGE = 100;
const OLDEST = -2 * PAGE;
/** One step of the script per tick, about as fast as a quick model writes. */
const TICK_MS = 16;

const TOOL_ICON: Record<string, typeof FileIcon> = { Searched: SearchIcon, Ran: TerminalIcon, Edited: PencilIcon };

function renderRow(row: Row) {
  switch (row.kind) {
    case "user":
      return (
        <Message role="user" meta="7:18 PM">
          {row.text}
        </Message>
      );
    case "reply":
      return (
        <Message role="assistant">
          <Markdown source={row.text} onOpenLink={() => {}} />
        </Message>
      );
    case "thinking":
      return <Reasoning source={row.text} streaming={!row.done} durationMs={row.done ? 4000 : undefined} />;
    case "reads":
      return (
        <TraceGroup icon={<FileIcon />} label={`Read ${row.files.length} files`}>
          {row.files.map((file) => (
            <ToolTrace key={file} icon={<FileIcon />} label="Read" secondary={file} />
          ))}
        </TraceGroup>
      );
    case "tool": {
      const Icon = TOOL_ICON[row.label.split(" ")[0]] ?? TerminalIcon;
      return (
        <ToolTrace icon={<Icon />} label={row.label} secondary={row.detail} status={row.state} trailing={row.state === "running" ? null : "0.8s"}>
          <TraceOutput label="Output" text={row.output} tone={row.state === "failed" ? "danger" : "default"} />
        </ToolTrace>
      );
    }
  }
}

const isTrace = (row: Row) => row.kind !== "user" && row.kind !== "reply";
const isTight = (row: Row, previous: Row) => isTrace(row) && isTrace(previous);
const getKey = (row: Row) => row.id;

/** A long session that opens with 2,000 rows and keeps writing while "Stream" is on. */
export default function Transcript() {
  const [items, setItems] = useState(() => rows(0, START));
  const [oldest, setOldest] = useState(0);
  const [loading, setLoading] = useState(false);
  const [streaming, setStreaming] = useState(false);
  const next = useRef(START);

  useEffect(() => {
    if (!streaming) return;
    let steps: Row[] = [];
    const timer = window.setInterval(() => {
      const first = steps.length === 0;
      if (first) {
        steps = arriving(rowAt(next.current));
        next.current += 1;
      }
      const step = steps.shift()!;
      setItems((current) => (first ? [...current, step] : [...current.slice(0, -1), step]));
    }, TICK_MS);
    return () => window.clearInterval(timer);
  }, [streaming]);

  const loadOlder = useCallback(() => {
    setLoading(true);
    window.setTimeout(() => {
      setItems((current) => {
        const first = Number(current[0].id.slice("row-".length));
        return first <= OLDEST ? current : [...rows(first - PAGE, first), ...current];
      });
      setOldest((current) => Math.max(OLDEST, current - PAGE));
      setLoading(false);
    }, 200);
  }, []);

  return (
    <div style={{ display: "flex", flexDirection: "column", height: "85vh" }}>
      <MessageScroller
        items={items}
        getKey={getKey}
        renderItem={renderRow}
        isTight={isTight}
        label="Conversation"
        older={{ hasMore: oldest > OLDEST, loading, onLoad: loadOlder }}
      />
      <Stack direction="row" gap={3} align="center">
        <Button onClick={() => setStreaming((on) => !on)}>{streaming ? "Stop" : "Stream"}</Button>
        <Text as="span" tone="muted">
          <span data-testid="count">{items.length}</span> rows
        </Text>
      </Stack>
    </div>
  );
}
