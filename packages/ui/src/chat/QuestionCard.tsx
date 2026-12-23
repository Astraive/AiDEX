"use client";

import { cn } from "cn";
import type { FormEvent } from "react";
import { Button } from "#components/ui/button";
import {
  Questionnaire,
  QuestionnaireChoice,
  QuestionnaireChoiceDescription,
  QuestionnaireChoices,
  QuestionnaireDescription,
  QuestionnaireError,
  QuestionnaireInput,
  QuestionnaireItem,
  QuestionnaireNext,
  QuestionnairePrevious,
  QuestionnaireProgress,
  QuestionnaireSubmit,
  QuestionnaireTitle,
} from "#components/ui/questionnaire";
import { MessageSquareIcon } from "../icons";
import { ToolTrace } from "./ToolTrace";

export type Question = {
  id: string;
  text: string;
  /** More about what the answer changes. */
  description?: string;
  /** Without options the answer is typed. */
  options?: readonly { label: string; description?: string }[];
  /** Several options may be picked. */
  multiple?: boolean;
  /** Adds a field for an answer that is not in the list. */
  allowOther?: boolean;
};

/** Question id to the picked labels or the typed text. */
export type QuestionAnswers = Record<string, string[]>;

export type QuestionCardProps = {
  requestId: string;
  questions: readonly Question[];
  status?: "asked" | "answered" | "cancelled";
  /** What was answered, shown once `status` is `answered`. */
  answers?: Readonly<Record<string, readonly string[]>>;
  /** Why nobody can answer any more. */
  unavailable?: string;
  busy?: boolean;
  /** Why the last answer was not accepted. */
  error?: string;
  onAnswer: (answers: QuestionAnswers) => void;
  /** Adds a button that goes on without an answer. */
  onCancel?: () => void;
};

/** Field names by position: an id from a tool may repeat or be empty. */
const fieldName = (index: number) => `question-${index}`;

function readAnswers(form: HTMLFormElement, questions: readonly Question[]): QuestionAnswers {
  const answers: QuestionAnswers = {};
  questions.forEach((question, index) => {
    const picked: string[] = [];
    for (const field of form.elements) {
      if (!(field instanceof HTMLInputElement) || field.name !== fieldName(index)) continue;
      if (field.type === "radio" || field.type === "checkbox") {
        const option = question.options?.[Number(field.value)];
        if (field.checked && option) picked.push(option.label);
      } else if (field.value.trim()) {
        picked.push(field.value.trim());
      }
    }
    answers[question.id] = picked;
  });
  return answers;
}

/**
 * Questions from the agent, one at a time: pick an option (or several), or type an answer. Number keys
 * pick, Enter goes on. Answered and skipped questions shrink to a line that opens to what was said.
 */
export function QuestionCard({
  requestId,
  questions,
  status = "asked",
  answers = {},
  unavailable,
  busy = false,
  error,
  onAnswer,
  onCancel,
}: QuestionCardProps) {
  if (status !== "asked") {
    const count = questions.length === 1 ? "a question" : `${questions.length} questions`;
    return (
      <ToolTrace icon={<MessageSquareIcon />} label={status === "answered" ? `Answered ${count}` : `Skipped ${count}`}>
        <dl className="flex flex-col gap-2 text-sm">
          {questions.map((question, index) => (
            <div key={index}>
              <dt className="text-muted-foreground">{question.text}</dt>
              <dd className="wrap-anywhere text-foreground">{answers[question.id]?.join(", ") || "No answer"}</dd>
            </div>
          ))}
        </dl>
      </ToolTrace>
    );
  }

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!busy) onAnswer(readAnswers(event.currentTarget, questions));
  };

  return (
    <div
      role="group"
      aria-label={questions.length === 1 ? "Question" : "Questions"}
      data-slot="question-card"
      className="flex w-full min-w-0 flex-col gap-3 rounded-xl border border-primary/40 bg-card p-4 text-sm"
    >
      {unavailable !== undefined ? (
        <>
          <ul className="flex flex-col gap-1">
            {questions.map((question, index) => (
              <li key={index}>{question.text}</li>
            ))}
          </ul>
          <p role="status" className="text-muted-foreground">
            {unavailable}
          </p>
        </>
      ) : (
        <Questionnaire
          key={requestId}
          shortcuts="numbers"
          items={questions.map((question, index) => ({
            name: fieldName(index),
            required: true,
            choices: question.options?.map((_, option) => ({ value: String(option) })),
          }))}
          onSubmit={submit}
        >
          <div className={cn("flex items-center gap-2 text-xs font-medium text-info", questions.length < 2 && "sr-only")}>
            <MessageSquareIcon size={16} aria-hidden="true" />
            <QuestionnaireProgress />
          </div>
          {questions.map((question, index) => (
            <QuestionnaireItem key={index} name={fieldName(index)} multiple={question.multiple} required disabled={busy}>
              <QuestionnaireTitle className="text-sm font-semibold wrap-anywhere">{question.text}</QuestionnaireTitle>
              {question.description ? <QuestionnaireDescription>{question.description}</QuestionnaireDescription> : null}
              {question.options?.length ? (
                <QuestionnaireChoices>
                  {question.options.map((option, position) => (
                    <QuestionnaireChoice key={position} value={String(position)} className="min-h-(--aidex-control-xl)">
                      <span className="wrap-anywhere">{option.label}</span>
                      {option.description ? (
                        <QuestionnaireChoiceDescription className="wrap-anywhere">{option.description}</QuestionnaireChoiceDescription>
                      ) : null}
                    </QuestionnaireChoice>
                  ))}
                </QuestionnaireChoices>
              ) : null}
              {!question.options?.length || question.allowOther ? (
                <QuestionnaireInput
                  aria-label={question.options?.length ? "Another answer" : question.text}
                  placeholder={question.options?.length ? "Another answer" : "Type your answer"}
                  autoComplete="off"
                />
              ) : null}
              <QuestionnaireError>Choose or type an answer first.</QuestionnaireError>
            </QuestionnaireItem>
          ))}
          {error !== undefined ? (
            <p role="alert" className="wrap-anywhere text-destructive">
              {error}
            </p>
          ) : null}
          <div className="flex flex-wrap items-center justify-end gap-2">
            <QuestionnairePrevious variant="ghost" className="mr-auto min-h-0" disabled={busy} />
            {onCancel ? (
              <Button variant="ghost" disabled={busy} onClick={onCancel}>
                Go on without an answer
              </Button>
            ) : null}
            <QuestionnaireNext className="min-h-0" disabled={busy} />
            <QuestionnaireSubmit className="min-h-0" disabled={busy}>
              {questions.length === 1 ? "Send answer" : "Send answers"}
            </QuestionnaireSubmit>
          </div>
        </Questionnaire>
      )}
    </div>
  );
}
