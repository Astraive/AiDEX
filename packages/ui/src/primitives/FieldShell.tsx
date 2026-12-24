import { cn } from "cn";
import { useId, type ReactNode } from "react";
import { Field, FieldDescription, FieldError, FieldLabel } from "#components/ui/field";

export type FieldText = {
  label: string;
  /** Hide the label only when surrounding content makes the field's purpose clear. */
  labelVisibility?: "visible" | "hidden";
  /** Helper text under the field, linked to the control. */
  hint?: string;
  /** Validation message shown under the field, announced when it appears and linked to the control. */
  error?: string;
};

/** Ids that tie a control to its label, hint and error. `describedBy` keeps what the caller passed first. */
export function useFieldIds(id: string | undefined, { hint, error }: Pick<FieldText, "hint" | "error">, describedBy?: string) {
  const generatedId = useId();
  const controlId = id ?? generatedId;
  const hintId = `${controlId}-hint`;
  const errorId = `${controlId}-error`;
  return {
    controlId,
    labelId: `${controlId}-label`,
    hintId,
    errorId,
    describedBy: [describedBy, hint && hintId, error && errorId].filter(Boolean).join(" ") || undefined,
  };
}

/** Classes of a label over a field or a group of choices. */
export const labelClasses = (visibility: FieldText["labelVisibility"] = "visible") =>
  visibility === "hidden" ? "sr-only" : "text-(length:--aidex-text-label) font-medium text-(--aidex-color-text-secondary)";

type FieldShellProps = FieldText & {
  ids: ReturnType<typeof useFieldIds>;
  className?: string;
  children: ReactNode;
};

/**
 * Label, hint and error around one control; every form field in this folder uses it. It fills its
 * parent; in a row it takes the room the others leave, so a button beside it keeps its whole label, but
 * never less than 5rem (or the whole parent, when that is narrower).
 */
export function FieldShell({ ids, label, labelVisibility, hint, error, className, children }: FieldShellProps) {
  return (
    // One control needs no group around it. `relative` keeps a hidden label inside the field's scroll container.
    // The button beside it may shrink too, and a fraction of a pixel already cuts its label off.
    <Field role={undefined} className={cn("relative min-w-[min(100%,5rem)] shrink-[9999] gap-(--aidex-space-1-5)", className)}>
      <FieldLabel id={ids.labelId} htmlFor={ids.controlId} className={labelClasses(labelVisibility)}>
        {label}
      </FieldLabel>
      {children}
      {hint ? (
        <FieldDescription id={ids.hintId} className="mt-0 text-(length:--aidex-text-label)">
          {hint}
        </FieldDescription>
      ) : null}
      {error ? <FieldError id={ids.errorId}>{error}</FieldError> : null}
    </Field>
  );
}
