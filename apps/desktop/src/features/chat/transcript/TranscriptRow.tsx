import { Reasoning } from "@aidex/ui/chat";
import { isCodingTool } from "../../../lib/toolDescriptions";
import { ArtifactRow, PlanRow } from "./rows/ArtifactRows";
import { CodingRow } from "./rows/CodingRow";
import { NoticeRow, TextRow, UserRow } from "./rows/MessageRows";
import { ApprovalRow, DividerRow, EndRow, ProcessRow, QuestionRow, SubagentsRow, TodosRow } from "./rows/RunRows";
import { OtherToolRow, SkillLoadRow, WebFetchRow, WebSearchRows } from "./rows/ToolRows";
import { toolKindOf } from "./toolKinds";
import type { ToolItem, TranscriptItem } from "./transcriptItems";
import { useTranscript } from "./TranscriptContext";

function ReasoningRow({ item }: { item: Extract<TranscriptItem, { type: "reasoning" }> }) {
  const { openLink } = useTranscript();
  return <Reasoning source={item.text} streaming={item.isWriting} onOpenLink={openLink} />;
}

function ToolRow({ item }: { item: ToolItem }) {
  const { part, phase } = item;
  switch (toolKindOf(part.toolName)) {
    case "web_fetch":
      return <WebFetchRow part={part} phase={phase} />;
    case "skill_load":
      return <SkillLoadRow part={part} phase={phase} />;
    case "artifact_create":
      return <ArtifactRow part={part} phase={phase} updated={false} />;
    case "artifact_update":
      return <ArtifactRow part={part} phase={phase} updated />;
    case "plan_propose":
      return <PlanRow part={part} phase={phase} />;
    case "coding":
      if (isCodingTool(part.toolName)) return <CodingRow item={item} name={part.toolName} />;
  }
  return <OtherToolRow part={part} phase={phase} />;
}

/** One row of a transcript. Needs a `TranscriptProvider`. */
export function TranscriptRow({ item }: { item: TranscriptItem }) {
  switch (item.type) {
    case "user":
      return <UserRow item={item} />;
    case "text":
      return <TextRow item={item} />;
    case "reasoning":
      return <ReasoningRow item={item} />;
    case "tool":
      return <ToolRow item={item} />;
    case "searches":
      return <WebSearchRows parts={item.parts} phase={item.phase} />;
    case "approval":
      return <ApprovalRow item={item} />;
    case "notice":
      return <NoticeRow item={item} />;
    case "process":
      return <ProcessRow item={item} />;
    case "todos":
      return <TodosRow item={item} />;
    case "subagents":
      return <SubagentsRow item={item} />;
    case "question":
      return <QuestionRow item={item} />;
    case "divider":
      return <DividerRow item={item} />;
    case "end":
      return <EndRow item={item} />;
  }
}
