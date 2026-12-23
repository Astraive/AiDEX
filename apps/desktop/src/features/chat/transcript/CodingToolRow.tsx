import { CodeBlock, Notice, WorkLogRow } from "@aidex/ui/components";
import { BotIcon, FileTextIcon, FolderIcon, GitBranchIcon, PencilIcon, SearchIcon, TerminalIcon, TrashIcon } from "@aidex/ui/icons";
import { Stack, Text } from "@aidex/ui/primitives";
import { prettyJson } from "../../../lib/jsonText";
import { describeTool, isCodingTool, toolDetail, type CodingToolName } from "../../../lib/toolDescriptions";
import { RawDisclosure } from "../../system/RawDisclosure";
import { ToolArguments } from "./MessageContent";
import { useTranscript } from "./TranscriptContext";
import type { ToolEntry } from "./transcriptModel";
import { useFullContent } from "./useFullContent";

function iconFor(name: CodingToolName) {
  if (name === "shell_exec") return <TerminalIcon />;
  if (name === "fs_delete") return <TrashIcon />;
  if (name === "fs_write" || name === "fs_patch") return <PencilIcon />;
  if (name === "fs_list") return <FolderIcon />;
  if (name === "fs_glob" || name === "fs_search") return <SearchIcon />;
  if (name.startsWith("git_")) return <GitBranchIcon />;
  if (name.startsWith("agent_")) return <BotIcon />;
  return <FileTextIcon />;
}

/** A file, Git, command, or sub-agent call as one plain line; expands to what went in and came out. */
export function CodingToolRow({ entry }: { entry: ToolEntry }) {
  const name = entry.call.name;
  if (!isCodingTool(name)) return null;
  const tool = describeTool(
    { name, arguments: entry.call.arguments },
    { text: entry.result?.content, pending: entry.pending },
  );
  return (
    <WorkLogRow
      icon={iconFor(name)}
      label={tool.title}
      secondary={tool.target ?? undefined}
      status={tool.status}
      statusText={tool.statusText}
      trailing={tool.facts.length ? <Text tone="muted">{tool.facts.join(" · ")}</Text> : undefined}
    >
      <CodingToolDetail entry={entry} name={name} />
    </WorkLogRow>
  );
}

/** Mounted when the row first opens, so a long result is only read then. */
function CodingToolDetail({ entry, name }: { entry: ToolEntry; name: CodingToolName }) {
  const { scope } = useTranscript();
  const full = useFullContent(entry.result, scope);
  const result = full.content ?? entry.result?.content;
  const detail = toolDetail(name, entry.call.arguments, result);
  return (
    <Stack gap={3}>
      {detail.sections.map((section) => (
        <CodeBlock key={section.title} title={section.title} language={section.language} code={section.text} />
      ))}
      {full.loading && <Text tone="muted">Loading the full result…</Text>}
      {full.error && <Notice tone="danger">{full.error}</Notice>}
      {detail.notes.map((note) => (
        <Text key={note} tone="muted">
          {note}
        </Text>
      ))}
      <RawDisclosure label="Raw request and result">
        <Stack gap={3}>
          <CodeBlock title={name} language="json" code={prettyJson(entry.call.arguments)} />
          {entry.call.arguments_truncated && (
            <ToolArguments scope={scope} index={entry.owner.original_index} callIndex={entry.callIndex} />
          )}
          {result !== undefined && <CodeBlock title="Result" code={prettyJson(result)} />}
        </Stack>
      </RawDisclosure>
    </Stack>
  );
}
