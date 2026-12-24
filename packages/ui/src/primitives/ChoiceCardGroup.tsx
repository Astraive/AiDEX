"use client";

import { cn } from "cn";
import { useId, type ReactNode } from "react";
import { Field, FieldContent, FieldLabel } from "#components/ui/field";
import { RadioGroup, RadioGroupItem } from "#components/ui/radio-group";
import { RULED_LIST } from "./CheckboxGroup";
import { labelClasses } from "./FieldShell";

export type ChoiceCardOption<Value extends string> = {
  value: Value;
  title: string;
  description?: ReactNode;
  icon?: ReactNode;
  /** Trailing detail such as a size estimate or a badge. */
  meta?: ReactNode;
  disabled?: boolean;
};

export type ChoiceCardGroupProps<Value extends string> = {
  /** Group legend. */
  label: string;
  labelVisibility?: "visible" | "hidden";
  options: readonly ChoiceCardOption<Value>[];
  value: Value;
  onValueChange: (value: Value) => void;
  columns?: 1 | 2 | 3;
  /** `cards` are bordered tiles; `rows` are a ruled list for compact forms. */
  variant?: "cards" | "rows";
  className?: string;
};

/** Side by side only while the group itself is wide enough for the text. */
const COLUMNS = {
  1: "",
  2: "@min-[40rem]/choices:grid-cols-2",
  3: "@min-[40rem]/choices:grid-cols-3",
} as const;

/** The border, the tint of the chosen card and the focus ring come with `FieldLabel` around a `Field`. */
const CARD =
  "*:data-[slot=field]:px-(--aidex-space-4) *:data-[slot=field]:py-(--aidex-space-3) not-has-data-checked:not-has-data-disabled:hover:border-input has-data-checked:border-(--aidex-color-accent-border) dark:has-data-checked:border-(--aidex-color-accent-border)";
const ROW =
  "*:data-[slot=field]:px-(--aidex-space-1) *:data-[slot=field]:py-(--aidex-space-3) has-[>[data-slot=field]]:rounded-none has-[>[data-slot=field]]:border-x-0 has-[>[data-slot=field]]:border-t-0 not-last:border-b not-last:border-(--aidex-color-border-subtle) last:has-[>[data-slot=field]]:border-b-0 has-data-checked:border-(--aidex-color-border-subtle) has-data-checked:bg-transparent dark:has-data-checked:border-(--aidex-color-border-subtle) dark:has-data-checked:bg-transparent";

/** Single choice presented as cards; arrow keys move the selection. */
export function ChoiceCardGroup<Value extends string>({
  label,
  labelVisibility,
  options,
  value,
  onValueChange,
  columns = 1,
  variant = "cards",
  className,
}: ChoiceCardGroupProps<Value>) {
  const labelId = useId();
  const rows = variant === "rows";
  // Side by side, the detail goes under the text instead of squeezing it.
  const detail = (option: ChoiceCardOption<Value>, className: string) =>
    option.meta ? (
      <span className={cn("text-(length:--aidex-text-label) text-muted-foreground", className)}>{option.meta}</span>
    ) : null;
  return (
    // `relative` keeps a hidden label inside the group's scroll container.
    <div className={cn("@container/choices relative flex min-w-0 flex-col gap-(--aidex-space-2)", className)}>
      <div id={labelId} className={labelClasses(labelVisibility)}>
        {label}
      </div>
      <RadioGroup
        aria-labelledby={labelId}
        value={value}
        onValueChange={(next) => {
          if (next !== null) onValueChange(next as Value);
        }}
        className={rows ? cn(RULED_LIST, "gap-0") : cn("gap-(--aidex-space-3)", COLUMNS[columns])}
      >
        {options.map((option) => (
          <FieldLabel
            key={option.value}
            className={cn("cursor-pointer font-normal", rows ? ROW : CARD, option.disabled && "cursor-not-allowed opacity-50")}
          >
            <Field role={undefined} orientation="horizontal" className="gap-(--aidex-space-3)">
              <RadioGroupItem value={option.value} disabled={option.disabled} className="cursor-[inherit]" />
              {option.icon ? (
                <span className="inline-flex shrink-0 text-(--aidex-color-text-secondary) [&_svg]:size-(--aidex-icon-xl)">
                  {option.icon}
                </span>
              ) : null}
              <FieldContent className="min-w-0 gap-(--aidex-space-1)">
                <span className="text-sm leading-(--aidex-leading-sm) font-medium">{option.title}</span>
                {option.description ? (
                  <span className="text-(length:--aidex-text-label) leading-normal text-(--aidex-color-text-secondary)">
                    {option.description}
                  </span>
                ) : null}
                {columns > 1 ? detail(option, "leading-normal") : null}
              </FieldContent>
              {columns === 1 ? detail(option, "shrink-0 whitespace-nowrap") : null}
            </Field>
          </FieldLabel>
        ))}
      </RadioGroup>
    </div>
  );
}
