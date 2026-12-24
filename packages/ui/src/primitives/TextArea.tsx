import { cn } from "cn";
import type { ComponentPropsWithRef } from "react";
import { Textarea } from "#components/ui/textarea";
import { FieldShell, useFieldIds, type FieldText } from "./FieldShell";

export type TextAreaProps = ComponentPropsWithRef<"textarea"> &
  FieldText & {
    /** Monospace text, for prompts, configuration, and skill definitions. */
    monospace?: boolean;
    /** Applied to the outer wrapper, not the textarea. */
    className?: string;
  };

/** Multi-line text field with label, hint, and error, styled to the field system. */
export function TextArea({
  label,
  labelVisibility,
  hint,
  error,
  monospace = false,
  className,
  id,
  rows = 5,
  "aria-describedby": describedBy,
  ...textareaProps
}: TextAreaProps) {
  const ids = useFieldIds(id, { hint, error }, describedBy);
  return (
    <FieldShell ids={ids} label={label} labelVisibility={labelVisibility} hint={hint} error={error} className={className}>
      <Textarea
        {...textareaProps}
        id={ids.controlId}
        rows={rows}
        // `rows` sets the height and the user drags it from there; upstream sizes to the content instead.
        className={cn(
          "field-sizing-fixed resize-y px-(--aidex-control-pad-x) text-sm",
          monospace && "font-mono text-(length:--aidex-text-label) leading-[1.54]",
        )}
        aria-invalid={error ? true : textareaProps["aria-invalid"]}
        aria-describedby={ids.describedBy}
      />
    </FieldShell>
  );
}
