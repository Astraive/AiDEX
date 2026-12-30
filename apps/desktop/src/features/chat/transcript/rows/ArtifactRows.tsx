import { useEffect, useState, type ReactNode } from "react";
import { ArtifactCard, Notice } from "@aidex/ui/components";
import { PlanCard, ToolTrace } from "@aidex/ui/chat";
import { ClipboardCheckIcon, CopyIcon, DownloadIcon, FileTextIcon } from "@aidex/ui/icons";
import { Button, IconButton } from "@aidex/ui/primitives";
import { toolDetails } from "@aidex/client/chat";
import type { ArtifactMeta, ArtifactToolResult, PlanToolResult } from "@aidex/client/dto/artifacts";
import { toAidexError } from "@aidex/client/errors";
import { useToast } from "../../../../app/providers/toast";
import { jsonStringField, parseJson } from "../../../../lib/jsonText";
import { artifactFileName, downloadText, readArtifact } from "../../artifacts/artifactContent";
import { argumentsOf, resultOf, toolOutcome, type ToolPart } from "../toolKinds";
import { useTranscript } from "../TranscriptContext";
import { FailureDetail, useResult, type ToolRowProps } from "./ToolRows";

/** A call that has made nothing yet, or failed. Why it failed is read once the row opens. */
function PendingRow({ part, phase, icon, running, failed }: ToolRowProps & { icon: ReactNode; running: string; failed: string }) {
  const { status, statusText } = toolOutcome(part, phase);
  return (
    <ToolTrace icon={icon} label={status === "running" ? running : failed} status={status} statusText={statusText}>
      {status === "failed" && resultOf(part) !== undefined ? <FailureDetail part={part} /> : undefined}
    </ToolTrace>
  );
}

const isDone = ({ part, phase }: ToolRowProps): boolean =>
  resultOf(part) !== undefined && toolOutcome(part, phase).status === "completed";

/** `artifact_create` and `artifact_update`: the artifact as a card with Open and Download. */
export function ArtifactRow({ updated, ...props }: ToolRowProps & { updated: boolean }) {
  if (isDone(props)) return <SavedArtifact part={props.part} updated={updated} />;
  const name = jsonStringField(argumentsOf(props.part), "name") ?? "an artifact";
  return updated ? (
    <PendingRow {...props} icon={<FileTextIcon />} running="Updating an artifact" failed="Update an artifact" />
  ) : (
    <PendingRow {...props} icon={<FileTextIcon />} running={`Creating ${name}`} failed={`Create ${name}`} />
  );
}

function SavedArtifact({ part, updated }: { part: ToolPart; updated: boolean }) {
  const { openArtifact, downloadArtifact } = useTranscript();
  const result = useResult(part);
  const meta = parseJson<ArtifactToolResult>(result.text)?.artifact;
  if (!meta) {
    if (result.error) return <Notice tone="danger">{result.error}</Notice>;
    return <ToolTrace icon={<FileTextIcon />} label="Saved an artifact" />;
  }
  const open = () => openArtifact({ id: meta.id, name: meta.name, meta });
  return (
    <ArtifactCard
      name={meta.name}
      kind={meta.kind}
      size={meta.size}
      createdAt={updated ? meta.updated_at : meta.created_at}
      detail={updated ? "Updated" : (meta.language ?? undefined)}
      onOpen={open}
      actions={
        <>
          <Button variant="ghost" onClick={open}>
            Open
          </Button>
          <Button variant="ghost" icon={<DownloadIcon />} onClick={() => downloadArtifact(meta.id)}>
            Download
          </Button>
        </>
      }
    />
  );
}

/** `plan_propose`: a plan with Copy and Download, and in an open thread what to do with it. */
export function PlanRow(props: ToolRowProps) {
  if (isDone(props)) return <SavedPlan part={props.part} />;
  return <PendingRow {...props} icon={<ClipboardCheckIcon />} running="Proposing a plan" failed="Propose a plan" />;
}

/** The plan as the model wrote it, the way it is stored: a title is added when it has none. */
function planOf(part: ToolPart): string | undefined {
  if (toolDetails(part).arguments?.truncated) return undefined;
  const { title, markdown } = parseJson<{ title?: string; markdown?: unknown }>(argumentsOf(part)) ?? {};
  if (typeof markdown !== "string") return undefined;
  return markdown.trimStart().startsWith("#") ? markdown : `# ${(title ?? "").trim()}\n\n${markdown}`;
}

/** The text of a plan. One too long for the arguments shown is read from its artifact. */
function usePlanText(part: ToolPart, meta: ArtifactMeta | undefined): { markdown?: string; error?: string } {
  const written = planOf(part);
  const [read, setRead] = useState<{ markdown?: string; error?: string }>({});
  const id = written === undefined ? meta?.id : undefined;
  useEffect(() => {
    if (!id) return;
    let isCurrent = true;
    readArtifact(id, 512 * 1024).then(
      (data) => isCurrent && setRead({ markdown: data.encoding === "utf8" ? data.text : "" }),
      (caught) => isCurrent && setRead({ error: toAidexError(caught).message }),
    );
    return () => {
      isCurrent = false;
    };
  }, [id]);
  return written === undefined ? read : { markdown: written };
}

function SavedPlan({ part }: { part: ToolPart }) {
  const { planStatus, planActions, openLink } = useTranscript();
  const notify = useToast();
  const result = useResult(part);
  const saved = parseJson<PlanToolResult>(result.text);
  const meta = saved?.artifact;
  const { markdown, error } = usePlanText(part, meta);
  if (!meta) {
    if (result.error) return <Notice tone="danger">{result.error}</Notice>;
    return <ToolTrace icon={<ClipboardCheckIcon />} label="Proposed a plan" />;
  }
  // The result holds the status the plan had when it was made. Where the current one can be looked up, only
  // that one offers Implement: until it is known, a newer plan may have taken this one's place.
  const known = planStatus?.(meta.id);
  const status = known ?? meta.plan_status ?? "active";
  const canImplement = (planStatus ? known : status) === "active";
  const copy = (text: string) =>
    navigator.clipboard.writeText(text).then(
      () => notify("Plan copied.", "success"),
      () => notify("The plan could not be copied.", "danger"),
    );
  return (
    <>
      <PlanCard
        markdown={markdown ?? `# ${saved.title}`}
        status={status}
        onOpenLink={openLink}
        headerActions={
          <>
            <IconButton
              size="sm"
              label="Copy plan"
              icon={<CopyIcon />}
              disabled={!markdown}
              onClick={() => markdown && void copy(markdown)}
            />
            <IconButton
              size="sm"
              label="Download plan"
              icon={<DownloadIcon />}
              disabled={!markdown}
              onClick={() => markdown && downloadText(markdown, artifactFileName(meta))}
            />
          </>
        }
        actions={
          planActions && canImplement ? (
            <>
              <Button
                variant="primary"
                disabled={planActions.disabled || !markdown}
                onClick={() => markdown && planActions.implement(markdown)}
              >
                Implement
              </Button>
              <Button
                variant="outline"
                disabled={!markdown}
                onClick={() => markdown && planActions.implementInNewChat(markdown)}
              >
                Implement in a new chat
              </Button>
            </>
          ) : undefined
        }
      />
      {error ? <Notice tone="danger">{error}</Notice> : null}
    </>
  );
}
