import { useState } from "react";
import { CodeDiff } from "@aidex/ui/components";
import { ToolTrace, TraceOutput, formatDuration } from "@aidex/ui/chat";
import {
  BotIcon,
  FileTextIcon,
  FolderIcon,
  GitBranchIcon,
  PencilIcon,
  SearchIcon,
  TerminalIcon,
  TrashIcon,
} from "@aidex/ui/icons";
import { Stack, Text } from "@aidex/ui/primitives";
import { toolDetails } from "@aidex/client/chat";
import { parseJson } from "../../../../lib/jsonText";
import { describeTool, toolDetail, type CodingToolName } from "../../../../lib/toolDescriptions";
import { argumentsOf, liveOutputOf, pendingOf, resultOf } from "../toolKinds";
import type { ToolItem } from "../transcriptItems";
import { wholeResultSource, useSavedText } from "../useSavedText";
import { MissingText } from "./SavedText";
import { ArgumentsDetail, useResult } from "./ToolRows";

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

type Props = { item: ToolItem; name: CodingToolName };

/** A file, Git, command, or sub-agent call as one plain line; opens to what went in and came out. */
export function CodingRow({ item, name }: Props) {
  const { part, phase } = item;
  const result = resultOf(part);
  const tool = describeTool({ name, arguments: argumentsOf(part) }, { text: result, pending: pendingOf(phase) });
  const took = toolDetails(part).progress?.duration_ms;
  // The result of a command says how long it ran itself.
  const facts = [...tool.facts, ...(took !== undefined && took >= 1000 && name !== "shell_exec" ? [formatDuration(took)] : [])];
  // What a command prints shows while it runs, unless someone closed the row.
  const isPrinting = result === undefined && (item.live !== undefined || liveOutputOf(part) !== undefined);
  const [chosen, setChosen] = useState<boolean>();
  return (
    <ToolTrace
      icon={iconFor(name)}
      label={tool.title}
      secondary={tool.target ?? undefined}
      status={tool.status}
      statusText={tool.statusText}
      trailing={facts.length ? facts.join(" · ") : undefined}
      expanded={chosen ?? isPrinting}
      onExpandedChange={setChosen}
    >
      <CodingDetail item={item} name={name} />
    </ToolTrace>
  );
}

type ChangedFile = { path?: string; unified?: string | null };

/** The change a call made, which only its complete output holds. */
function useChanges({ part, run }: ToolItem, name: CodingToolName): { path: string; patch: string }[] {
  const isChange = name === "fs_write" || name === "fs_patch" || name === "fs_delete";
  const source = isChange && part.state === "output-available" ? wholeResultSource(run, toolDetails(part)) : undefined;
  const { text, isWhole } = useSavedText(source, undefined);
  const files = source && isWhole ? parseJson<{ diff?: { files?: ChangedFile[] } }>(text)?.diff?.files : undefined;
  if (!Array.isArray(files)) return [];
  return files.flatMap(({ path, unified }) => (path && unified ? [{ path, patch: unified }] : []));
}

/** Mounted when the row first opens, so a long result is only read then. */
function CodingDetail({ item, name }: Props) {
  const { part, live } = item;
  const result = useResult(part);
  const changes = useChanges(item, name);
  const { sections, notes } = toolDetail(name, argumentsOf(part), result.text);
  const printed = result.text === undefined ? (live?.text ?? liveOutputOf(part)) : undefined;
  const isCut = live?.truncated ?? toolDetails(part).output_truncated;
  const isFailed = part.state === "output-error" || part.state === "output-denied";
  return (
    <Stack gap={3}>
      {sections
        .filter(({ title }) => !changes.length || title !== "Changed files")
        .map(({ title, text }) => (
          <TraceOutput key={title} label={title} text={text} tone={isFailed && title === "Why" ? "danger" : undefined} />
        ))}
      {changes.map(({ path, patch }) => (
        <CodeDiff key={path} fileName={path} patch={patch} />
      ))}
      {printed ? (
        <TraceOutput label="Output so far" text={printed} live note={isCut ? "Only the end of a long output is shown." : undefined} />
      ) : null}
      <MissingText saved={result} />
      {notes.map((note) => (
        <Text key={note} tone="muted">
          {note}
        </Text>
      ))}
      <ToolTrace label="Raw request and result">
        <ArgumentsDetail part={part} title={name} />
        {result.text ? <TraceOutput label="Result" text={result.text} /> : null}
      </ToolTrace>
    </Stack>
  );
}
