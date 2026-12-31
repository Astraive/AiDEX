import { useState } from "react";
import { Notice, TranscriptDivider } from "@aidex/ui/components";
import { QuestionCard, SubagentList, TodoList, ToolTrace, TraceOutput, UsageLine, type QuestionAnswers } from "@aidex/ui/chat";
import { ArrowRightLeftIcon, CopyIcon, GitBranchIcon, RotateCcwIcon, TerminalIcon } from "@aidex/ui/icons";
import { Button, IconButton, Stack, Text } from "@aidex/ui/primitives";
import type { RunUsage } from "@aidex/client/chat";
import type { Question } from "@aidex/client/dto/events";
import type { RuntimeAnswer } from "@aidex/client/dto/runtimeSession";
import type { Run } from "@aidex/client/dto/sessions";
import { call } from "@aidex/client/rpc";
import { useToast } from "../../../../app/providers/toast";
import { asSentence, errorText } from "../../../../lib/errorText";
import { count } from "../../../../lib/toolDescriptions";
import { ApprovalRequestCard } from "../../../approvals/ApprovalRequestCard";
import type { TranscriptItem } from "../transcriptItems";
import { useDecisions, useTranscript } from "../TranscriptContext";

type Row<T extends TranscriptItem["type"]> = { item: Extract<TranscriptItem, { type: T }> };

const LAPSED = "The work ended before anyone answered, so this request is not valid any more.";
const READ_ONLY = "Open the thread to answer this request.";

/** A request that waits, with all it would change; one that nobody can answer any more says why. */
export function ApprovalRow({ item: { approval, isLapsed } }: Row<"approval">) {
  const decisions = useDecisions();
  return (
    <ApprovalRequestCard
      // Kept open in place of its buttons, so what was asked can still be read.
      approval={isLapsed ? { ...approval, status: "pending" } : approval}
      workspace={decisions?.workspace}
      busy={decisions?.isBusy(approval.id)}
      error={decisions?.errorOf(approval.id)}
      unavailable={isLapsed ? LAPSED : decisions ? decisions.unavailable : READ_ONLY}
      autoFocus={decisions?.first === approval.id}
      onDecide={(approved, shown) => decisions?.decide(shown, approved)}
    />
  );
}

/** What a process of the run prints that belongs to no command shown. */
export function ProcessRow({ item: { output, isLive } }: Row<"process">) {
  return (
    <ToolTrace icon={<TerminalIcon />} label="Program output" status={isLive ? "running" : "completed"} defaultExpanded={isLive}>
      <TraceOutput
        label="Output"
        text={output.text}
        live={isLive}
        note={output.truncated ? "Only the end of a long output is shown." : undefined}
      />
    </ToolTrace>
  );
}

export function TodosRow({ item: { phases } }: Row<"todos">) {
  return <TodoList phases={phases} />;
}

export function SubagentsRow({ item: { subagents } }: Row<"subagents">) {
  return (
    <SubagentList
      agents={subagents.map(({ subagent_id, name, status, description, current_tool, tool_calls, tokens }) => ({
        id: subagent_id,
        name,
        status,
        description: description ?? undefined,
        activity: current_tool ?? undefined,
        toolCalls: tool_calls ?? undefined,
        tokens: tokens ?? undefined,
      }))}
    />
  );
}

/** The answers as the runtime takes them: what was picked, and what was typed. */
function answersOf(questions: readonly Question[], answers: QuestionAnswers): RuntimeAnswer[] {
  return questions.map(({ id, options }, index) => {
    const given = answers[index] ?? [];
    const labels = new Set(options.map(({ label }) => label));
    const typed = given.filter((text) => !labels.has(text)).join("\n");
    return { id, selected: given.filter((text) => labels.has(text)), text: typed || null };
  });
}

/** Questions of the agent. The run goes on once they are answered, and only it says that they are. */
export function QuestionRow({ item: { request } }: Row<"question">) {
  const { scope } = useTranscript();
  const [isBusy, setIsBusy] = useState(false);
  const [error, setError] = useState<string>();
  const reply = async (answer: { type: "answers"; answers: RuntimeAnswer[] } | { type: "cancelled" }) => {
    setIsBusy(true);
    setError(undefined);
    try {
      const session_id = scope.session_id ?? "";
      await call("runtime.session.answer", { session_id, request_id: request.request_id, reply: answer });
    } catch (caught) {
      setError(errorText(caught));
      setIsBusy(false);
    }
  };
  return (
    <QuestionCard
      requestId={request.request_id}
      questions={request.questions.map((question) => ({ ...question, allowOther: question.options.length > 0 }))}
      busy={isBusy}
      error={error}
      onAnswer={(answers) => void reply({ type: "answers", answers: answersOf(request.questions, answers) })}
      onCancel={() => void reply({ type: "cancelled" })}
    />
  );
}

export function DividerRow({ item: { divider } }: Row<"divider">) {
  return (
    <TranscriptDivider
      label={divider.label}
      details={divider.details}
      icon={divider.kind === "fork" ? <GitBranchIcon /> : <ArrowRightLeftIcon />}
    />
  );
}

const known = <T,>(value: T | null | undefined): T | undefined => value ?? undefined;

/** What an answer used, and what the run had to do to get it. */
function Facts({ run, usage }: { run: Run; usage?: RunUsage }) {
  const { inference_retries: retries = 0, context_trimmed_messages: trimmed = 0 } = run;
  return (
    <>
      <UsageLine
        model={known(run.model_used)}
        inputTokens={known(usage?.input_tokens)}
        outputTokens={known(usage?.output_tokens)}
        cachedTokens={known(usage?.cache_read_tokens)}
        costMicroUsd={known(usage?.cost_micro_usd)}
        durationMs={run.updated_at > run.created_at ? run.updated_at - run.created_at : undefined}
      />
      {retries > 0 ? (
        <Text tone="muted">
          The model did not answer at once, so AiDEX asked {retries === 1 ? "once more" : `${retries} more times`}.
        </Text>
      ) : null}
      {trimmed > 0 ? (
        <Text tone="muted">
          Up to {count(trimmed, "older message")} did not fit into the model&apos;s context and {trimmed === 1 ? "was" : "were"} left out.
          Nothing is deleted from the thread.
        </Text>
      ) : null}
    </>
  );
}

const STOPPED: Partial<Record<Run["status"], string>> = {
  failed: "This did not work.",
  cancelled: "Stopped.",
  interrupted: "The work was interrupted before it was done.",
};

/** How an answer ended: what it used, or why it stopped and how to go on. */
export function EndRow({ item: { run, usage, text, isLatest } }: Row<"end">) {
  const { runActions } = useTranscript();
  const notify = useToast();
  const stopped = STOPPED[run.status];
  const copy = () =>
    navigator.clipboard.writeText(text).then(
      () => notify("Answer copied.", "success"),
      () => notify("The answer could not be copied.", "danger"),
    );
  const actions = isLatest && stopped ? runActions : undefined;
  return (
    <Stack gap={2}>
      {stopped ? (
        <Notice tone={run.status === "failed" ? "danger" : "info"}>
          {run.status === "failed" && run.error ? asSentence(run.error) : stopped}
          {run.status !== "failed" && run.error ? ` ${asSentence(run.error)}` : ""}
        </Notice>
      ) : null}
      {actions?.resume || actions?.retry ? (
        <Stack direction="row" gap={2} wrap>
          {actions.resume ? (
            <Button size="sm" variant="outline" disabled={actions.disabled} onClick={() => actions.resume?.(run)}>
              Resume
            </Button>
          ) : null}
          {actions.retry ? (
            <Button
              size="sm"
              variant="outline"
              icon={<RotateCcwIcon />}
              disabled={actions.disabled}
              onClick={() => actions.retry?.(run)}
            >
              Try again
            </Button>
          ) : null}
        </Stack>
      ) : null}
      <Stack direction="row" gap={2} align="center" wrap>
        {text ? <IconButton size="sm" label="Copy answer" icon={<CopyIcon />} onClick={() => void copy()} /> : null}
        <Facts run={run} usage={usage} />
      </Stack>
    </Stack>
  );
}
