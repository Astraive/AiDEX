"use client";

import { cn } from "cn";
import type { ChangeEventHandler, ComponentPropsWithRef, ReactNode } from "react";
import { Checkbox as BaseCheckbox } from "#components/ui/checkbox";
import { FieldContent, FieldLabel } from "#components/ui/field";
import { createCheckboxChangeEvent } from "./changeEvent";

export type CheckboxProps = Omit<
  ComponentPropsWithRef<"button">,
  "type" | "role" | "children" | "value" | "onChange" | "form"
> & {
  label: ReactNode;
  description?: ReactNode;
  checked?: boolean;
  defaultChecked?: boolean;
  /** Receives an event with `target.checked`, `target.name` and `target.value`, as a native checkbox gives. */
  onChange?: ChangeEventHandler<HTMLInputElement>;
  onCheckedChange?: (checked: boolean) => void;
  name?: string;
  /** What a form submits while the box is checked (default "on"). */
  value?: string;
  form?: string;
  required?: boolean;
  /** Applied to the outer label, not the box. */
  className?: string;
};

/** Checkbox with a label and an optional description; pressing either checks it. */
export function Checkbox({
  label,
  description,
  className,
  onChange,
  onCheckedChange,
  name,
  value,
  ...props
}: CheckboxProps) {
  return (
    <FieldLabel
      className={cn(
        "w-auto cursor-pointer items-start gap-(--aidex-control-gap) has-data-checked:bg-transparent dark:has-data-checked:bg-transparent",
        props.disabled && "cursor-not-allowed",
        className,
      )}
    >
      <BaseCheckbox
        {...props}
        name={name}
        value={value}
        onCheckedChange={(next) => {
          const checked = next === true;
          onChange?.(createCheckboxChangeEvent(checked, name, value));
          onCheckedChange?.(checked);
        }}
        // Centers the box on the first line of the label.
        className="mt-[calc((var(--aidex-leading-sm)-1rem)/2)] cursor-[inherit]"
      />
      <FieldContent className={cn("min-w-0", props.disabled && "opacity-50")}>
        <span className="text-sm leading-(--aidex-leading-sm) font-normal">{label}</span>
        {description ? (
          <span className="text-(length:--aidex-text-label) leading-normal font-normal text-muted-foreground">{description}</span>
        ) : null}
      </FieldContent>
    </FieldLabel>
  );
}
