import type { ReactNode } from "react";
import { ArtifactCard, CodeBlock, Markdown, Notice, WebResultList, urlHost } from "@aidex/ui/components";
import { ToolTrace, TraceGroup, TraceOutput, webSearchSummary } from "@aidex/ui/chat";
import { DownloadIcon, GlobeIcon, PlugIcon, SettingsIcon, SparklesIcon } from "@aidex/ui/icons";
import { Button, Stack, Text } from "@aidex/ui/primitives";
import { toolDetails, UNKNOWN_TOOL } from "@aidex/client/chat";
import type { WebFetchToolResult, WebSearchToolResult } from "@aidex/client/dto/web";
import { jsonStringField, parseJson, prettyJson } from "../../../../lib/jsonText";
import { argumentsOf, groupOutcome, liveOutputOf, parseMcpToolName, resultOf, toolOutcome, type RunPhase, type ToolOutcome, type ToolPart } from "../toolKinds";
import { useTranscript } from "../TranscriptContext";
import { argumentsSource, resultSource, useSavedText, type SavedTextView } from "../useSavedText";
import { MissingText, SavedOutput } from "./SavedText";

export type ToolRowProps = { part: ToolPart; phase: RunPhase };

/** What a call came to, in full: rows show their detail only once they are opened, so it is read then. */
export function useResult(part: ToolPart): SavedTextView {
  const { scope } = useTranscript();
  return useSavedText(resultSource(scope, toolDetails(part)), resultOf(part));
}

/** Why a call failed, as its result says. */
export function FailureDetail({ part }: { part: ToolPart }) {
  return <SavedOutput label="Error" saved={useResult(part)} tone="danger" />;
}

/** A result that has another form than its tool gives it. */
function OtherResult({ result }: { result: SavedTextView }) {
  return result.loading ? <Text tone="muted">Loading…</Text> : <SavedOutput label="Result" saved={result} />;
}

const isOpen = (status: ToolOutcome["status"]): boolean => status === "running" || status === "pending";

type LineProps = ToolRowProps & { icon: ReactNode; label: (status: ToolOutcome["status"]) => string; secondary?: string; children: ReactNode };

/** One call as a line that opens to `children`, or to why it failed. */
function ToolLine({ part, phase, icon, label, secondary, children }: LineProps) {
  const { status, statusText } = toolOutcome(part, phase);
  const hasResult = resultOf(part) !== undefined;
  return (
    <ToolTrace icon={icon} label={label(status)} secondary={secondary} status={status} statusText={statusText}>
      {!hasResult ? undefined : status === "failed" ? <FailureDetail part={part} /> : children}
    </ToolTrace>
  );
}

/** "Searched the web" with the query; opens to the results. */
function WebSearchRow(props: ToolRowProps) {
  const query = jsonStringField(argumentsOf(props.part), "query") ?? undefined;
  return (
    <ToolLine
      {...props}
      icon={<GlobeIcon />}
      label={(status) => (isOpen(status) ? "Searching the web" : webSearchSummary(1))}
      secondary={query}
    >
      <WebSearchResults part={props.part} />
    </ToolLine>
  );
}

function WebSearchResults({ part }: { part: ToolPart }) {
  const { openLink } = useTranscript();
  const result = useResult(part);
  const parsed = parseJson<WebSearchToolResult>(result.text);
  if (!parsed || !Array.isArray(parsed.results)) return <OtherResult result={result} />;
  return <WebResultList results={parsed.results} onOpenLink={openLink} emptyText={`No results for “${parsed.query}”.`} />;
}

/** One search, or "Searched the web N times" that opens to each of them. */
export function WebSearchRows({ parts, phase }: { parts: readonly ToolPart[]; phase: RunPhase }) {
  if (parts.length === 1) return <WebSearchRow part={parts[0]} phase={phase} />;
  return (
    <TraceGroup icon={<GlobeIcon />} label={webSearchSummary(parts.length)} {...groupOutcome(parts, phase)}>
      {parts.map((part) => (
        <WebSearchRow key={part.toolCallId} part={part} phase={phase} />
      ))}
    </TraceGroup>
  );
}

/** The path and query of a URL, as the muted detail next to its host. */
function urlPath(url: string | null): string | undefined {
  if (!url || !URL.canParse(url)) return undefined;
  const { pathname, search } = new URL(url);
  return pathname === "/" && !search ? undefined : `${pathname}${search}`;
}

/** "Read <host>"; opens to the page title, link, and the saved artifact for long pages. */
export function WebFetchRow(props: ToolRowProps) {
  const url = jsonStringField(argumentsOf(props.part), "url");
  const host = urlHost(url) ?? url ?? "a web page";
  return (
    <ToolLine
      {...props}
      icon={<GlobeIcon />}
      label={(status) => (isOpen(status) ? `Reading ${host}` : `Read ${host}`)}
      secondary={urlPath(url)}
    >
      <WebFetchDetail part={props.part} />
    </ToolLine>
  );
}

function excerpt(text: string | undefined, max = 280): string | undefined {
  if (!text) return undefined;
  const flat = text.replace(/\s+/g, " ").trim();
  return flat.length > max ? `${flat.slice(0, max - 1)}…` : flat;
}

function WebFetchDetail({ part }: { part: ToolPart }) {
  const { openLink, openArtifact, downloadArtifact } = useTranscript();
  const result = useResult(part);
  const parsed = parseJson<WebFetchToolResult>(result.text);
  const url = parsed?.final_url ?? jsonStringField(result.text, "final_url");
  if (!url) return <OtherResult result={result} />;
  const title = parsed?.title ?? jsonStringField(result.text, "title") ?? undefined;
  const facts = [
    parsed ? `HTTP ${parsed.status}` : null,
    parsed?.content_type || null,
    parsed?.truncated ? "cut at the size limit" : null,
  ].filter(Boolean);
  const page = parsed?.artifact;
  return (
    <Stack gap={3}>
      <WebResultList results={[{ title, url, snippet: excerpt(parsed?.text) }]} onOpenLink={openLink} />
      {facts.length > 0 && <Text tone="muted">{facts.join(" · ")}</Text>}
      {page && (
        <ArtifactCard
          name={page.name}
          kind="web_page"
          size={page.size}
          detail="Full page"
          titleLevel={4}
          onOpen={() => openArtifact({ id: page.id, name: page.name })}
          actions={
            <Button variant="ghost" icon={<DownloadIcon />} onClick={() => downloadArtifact(page.id)}>
              Download
            </Button>
          }
        />
      )}
      {parsed?.artifact_error && <Notice tone="warning">The full page could not be saved: {parsed.artifact_error}</Notice>}
    </Stack>
  );
}

/** "Loaded skill <name>"; opens to the instructions the model read. */
export function SkillLoadRow(props: ToolRowProps) {
  const name = jsonStringField(argumentsOf(props.part), "name") ?? "a skill";
  const words = { running: "Loading", pending: "Loading", completed: "Loaded", failed: "Load" };
  return (
    <ToolLine {...props} icon={<SparklesIcon />} label={(status) => `${words[status]} skill ${name}`}>
      <SkillBody part={props.part} />
    </ToolLine>
  );
}

function SkillBody({ part }: { part: ToolPart }) {
  const { openLink } = useTranscript();
  const result = useResult(part);
  return (
    <>
      {result.text ? <Markdown source={result.text} onOpenLink={openLink} breaks /> : null}
      <MissingText saved={result} />
    </>
  );
}

/** The arguments of a call as they were sent. */
export function ArgumentsDetail({ part, title = "Arguments" }: { part: ToolPart; title?: string }) {
  const { scope } = useTranscript();
  const saved = useSavedText(argumentsSource(scope, toolDetails(part)), argumentsOf(part));
  if (!saved.text || saved.text === "{}") return null;
  return (
    <>
      <CodeBlock title={title} language="json" code={prettyJson(saved.text)} />
      <MissingText saved={saved} />
    </>
  );
}

/** What the arguments of an unknown tool are about: the first of these that is there. */
const TARGETS = ["command", "path", "file_path", "file", "pattern", "query", "url", "description", "prompt"];

function targetOf(part: ToolPart): string | undefined {
  const text = argumentsOf(part);
  for (const field of TARGETS) {
    const value = jsonStringField(text, field);
    if (value) return excerpt(value, 200);
  }
  return undefined;
}

/** A tool AiDEX has no words for, from an MCP server or another program; opens to what went in and came out. */
export function OtherToolRow({ part, phase }: ToolRowProps) {
  const { status, statusText } = toolOutcome(part, phase);
  const mcp = parseMcpToolName(part.toolName);
  const name = part.toolName === UNKNOWN_TOOL ? (isOpen(status) ? "Using a tool" : "Used a tool") : part.toolName;
  const live = liveOutputOf(part);
  return (
    <ToolTrace
      icon={mcp ? <PlugIcon /> : <SettingsIcon />}
      label={mcp ? `${mcp.server} · ${mcp.tool}` : name}
      secondary={mcp ? undefined : targetOf(part)}
      status={status}
      statusText={statusText}
    >
      <Stack gap={3}>
        <ArgumentsDetail part={part} />
        {live ? (
          <TraceOutput
            label="Output so far"
            text={live}
            live
            note={toolDetails(part).output_truncated ? "Only a part of a long output is shown." : undefined}
          />
        ) : null}
        {status === "failed" && resultOf(part) !== undefined ? (
          <FailureDetail part={part} />
        ) : resultOf(part) !== undefined ? (
          <OutputDetail part={part} />
        ) : null}
      </Stack>
    </ToolTrace>
  );
}

function OutputDetail({ part }: { part: ToolPart }) {
  return <SavedOutput label="Output" saved={useResult(part)} />;
}
