import { CodeBlock, Markdown, Message, Reasoning, ToolTrace, TraceGroup, TraceOutput, UsageLine } from "../../../src/chat";
import { TranscriptDivider } from "../../../src/components";
import { ArrowRightLeftIcon, CopyIcon, FileIcon, GlobeIcon, PencilIcon, RefreshIcon, TerminalIcon } from "../../../src/icons";
import { IconButton, Stack } from "../../../src/primitives";
import { LONG_CODE, LONG_LINE } from "./script";
import { Section } from "./Section";

const REPLY = `The check compares with \`!=\`, so a list that is **already past the limit** counts as not full.

\`\`\`ts
// Past the limit counts as full too.
export function isFull(items: number): boolean {
  return items >= LIMIT;
}
\`\`\`

1. Changed the check in [limit.ts](https://example.com/limit).
2. Added a test for eleven items.

| Items | Before | After |
| --- | --- | --- |
| 10 | full | full |
| 11 | not full | full |`;

export function Messages() {
  return (
    <>
      <Section title="Messages">
        <Stack gap={5}>
          <Message
            role="user"
            meta="7:18 PM"
            actions={
              <>
                <IconButton label="Copy" size="sm" icon={<CopyIcon />} />
                <IconButton label="Edit" size="sm" icon={<PencilIcon />} />
              </>
            }
          >
            {"Why does the list let one more item in than it should?\nThe limit is 10."}
          </Message>
          <Reasoning source="The limit is checked in **two** places." durationMs={4200} />
          <Message role="assistant" actions={<IconButton label="Try again" size="sm" icon={<RefreshIcon />} />} meta={<UsageLine inputTokens={12_400} outputTokens={1_240} cachedTokens={8_000} costMicroUsd={31_000} durationMs={14_200} />}>
            <Markdown source={REPLY} onOpenLink={() => {}} />
          </Message>
          <TranscriptDivider label="Switched to Agent" details={["aidex", "Ask before changes"]} icon={<ArrowRightLeftIcon />} />
        </Stack>
      </Section>
      <Section title="Tool calls">
        <Stack gap={1}>
          <Reasoning source="" streaming />
          <ToolTrace icon={<FileIcon />} label="Read" secondary="src/items.ts">
            <CodeBlock title="src/items.ts" language="ts" code={LONG_CODE} />
          </ToolTrace>
          <ToolTrace icon={<FileIcon />} label="Read" secondary="dist/items.js">
            <CodeBlock title="dist/items.js" language="js" code={LONG_LINE} />
          </ToolTrace>
          <ToolTrace icon={<GlobeIcon />} label="Searching the web" secondary="bun test filter" status="running" trailing="3s" />
          <ToolTrace icon={<TerminalIcon />} label="Run bun run build" status="pending" />
          <ToolTrace icon={<TerminalIcon />} label="Ran bun test" secondary="src/limit.test.ts" status="failed" statusText="Exit code 1" trailing="0.8s" defaultExpanded>
            <TraceOutput label="Command" text="bun test src/limit.test.ts" />
            <TraceOutput label="Output" text={"expected true, received false\n1 fail"} tone="danger" note="Only the last 200 lines are shown." />
          </ToolTrace>
          <ToolTrace icon={<TerminalIcon />} label="Ran bun run dev" status="cancelled">
            <TraceOutput label="Output" text="Ready on port 3311" />
          </ToolTrace>
          <TraceGroup icon={<FileIcon />} label="Read 3 files" defaultExpanded>
            <ToolTrace icon={<FileIcon />} label="Read" secondary="src/limit.ts" />
            <ToolTrace icon={<FileIcon />} label="Read" secondary="src/a/very/long/path/that/does/not/fit/in/the/line/of/a/narrow/transcript/column/at/all/index.ts" />
            <ToolTrace icon={<FileIcon />} label="Read" secondary="README.md">
              <CodeBlock title="README.md" language="md" code={"# Limits\n\nHow many items fit."} />
            </ToolTrace>
          </TraceGroup>
        </Stack>
      </Section>
    </>
  );
}
