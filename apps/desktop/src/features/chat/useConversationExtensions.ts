import { useCallback, useEffect, useMemo, useRef } from "react";
import type { AidexMessage } from "@aidex/client/chat";
import { call } from "@aidex/client/rpc";
import type { PlanStatus, PlanToolResult } from "@aidex/client/dto/artifacts";
import { NATIVE_TOOL_NAMES } from "@aidex/client/dto/sessions";
import type { SkillSummary } from "@aidex/client/dto/skills";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { useBridgeQuery } from "../../hooks/useBridgeQuery";
import { useRpc } from "../../hooks/useRpc";
import { parseJson } from "../../lib/jsonText";
import { invocableSkills } from "./composer/skillSearch";
import { webSearchAvailability } from "./composer/useWebSearchToggle";
import { resultOf, type ToolPart } from "./transcript/toolKinds";

const toolParts = (messages: readonly AidexMessage[]): ToolPart[] =>
  messages.flatMap(({ parts }) => parts.filter((part) => part.type === "dynamic-tool"));

/** The plan artifact a `plan_propose` result names; the end of a long result is not here. */
function planArtifactId(result: string): string | null {
  const id = parseJson<PlanToolResult>(result)?.artifact?.id;
  if (typeof id === "string") return id;
  return /"artifact"\s*:\s*\{\s*"id"\s*:\s*"(art_[^"\\]+)"/.exec(result)?.[1] ?? null;
}

/** Ids of the plan artifacts the transcript shows a card for, in the order they were proposed. */
export function proposedPlanIds(messages: readonly AidexMessage[]): string[] {
  const ids = toolParts(messages).flatMap((part) => {
    const result = part.toolName === NATIVE_TOOL_NAMES.planPropose ? resultOf(part) : undefined;
    return (result && planArtifactId(result)) || [];
  });
  return [...new Set(ids)];
}

/**
 * The current status of `ids`. One `artifact.list` page holds the newest artifacts; plans older than
 * that page are read one by one (a conversation proposes few plans). A plan that cannot be read is
 * left out, so it never counts as active.
 */
async function loadPlanStatuses(sessionId: string, ids: readonly string[]): Promise<ReadonlyMap<string, PlanStatus>> {
  const statuses = new Map<string, PlanStatus>();
  const page = await call("artifact.list", { session_id: sessionId, limit: 100 });
  for (const artifact of page.artifacts) if (artifact.plan_status) statuses.set(artifact.id, artifact.plan_status);
  const older = await Promise.all(
    ids.filter((id) => !statuses.has(id)).map((id) => call("artifact.get", { id }).catch(() => null)),
  );
  for (const artifact of older) if (artifact?.plan_status) statuses.set(artifact.id, artifact.plan_status);
  return statuses;
}

/**
 * Skills, web search, and plan state a conversation's composer and transcript use: the invocable
 * skills of its project, whether web search is set up, and the current status of proposed plans.
 */
export function useConversationExtensions({
  sessionId,
  workspaceId,
  messages,
}: {
  sessionId: string | undefined;
  /** A registered project; without one only drive and plugin skills are listed. */
  workspaceId: string | undefined;
  messages: readonly AidexMessage[];
}) {
  const skillList = useRpc("skill.list", workspaceId ? { workspace_id: workspaceId } : undefined);
  const allSkills = skillList.data?.skills;
  const skills = useMemo(() => invocableSkills(allSkills), [allSkills]);
  const skill = useCallback(
    (id: string): SkillSummary | undefined => allSkills?.find((candidate) => candidate.id === id),
    [allSkills],
  );

  const webSettings = useRpc("web.settings.get");
  const web = webSearchAvailability(webSettings.data);

  // Plan cards show whether a newer plan superseded them, so the statuses follow new tool results.
  const { connectionKey, daemonRunning } = useAidexStatus();
  const planIds = proposedPlanIds(messages);
  const planKey = planIds.join(",");
  const plans = useBridgeQuery(
    () => loadPlanStatuses(sessionId ?? "", planIds),
    `${connectionKey}|plan-status|${sessionId ?? ""}|${planKey}`,
    daemonRunning && !!sessionId && planIds.length > 0,
  );
  const refetchPlans = plans.refetch;
  const toolResults = toolParts(messages).filter((part) => resultOf(part) !== undefined).length;
  const seen = useRef({ toolResults, planKey });
  useEffect(() => {
    const previous = seen.current;
    seen.current = { toolResults, planKey };
    // A new plan changes the query key, which reloads by itself.
    if (planKey && previous.planKey === planKey && previous.toolResults !== toolResults) refetchPlans();
  }, [toolResults, planKey, refetchPlans]);
  const statuses = plans.data;
  const planStatus = useCallback((id: string): PlanStatus | undefined => statuses?.get(id), [statuses]);

  return {
    skills,
    skillsLoading: skillList.loading,
    skillsFailed: !!skillList.error,
    refetchSkills: skillList.refetch,
    skill,
    web,
    refetchWeb: webSettings.refetch,
    planStatus,
  };
}
