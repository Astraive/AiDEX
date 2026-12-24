import { cn } from "cn";
import type { ReactNode } from "react";
import { FieldLegend, FieldSet } from "#components/ui/field";
import { Checkbox } from "./Checkbox";
import { labelClasses } from "./FieldShell";

export type CheckboxOption = {
  value: string;
  title: string;
  description?: ReactNode;
  /** Trailing detail such as a size or "Recommended". */
  meta?: ReactNode;
  disabled?: boolean;
};

export type CheckboxGroupProps = {
  /** Group legend. */
  label: string;
  labelVisibility?: "visible" | "hidden";
  options: readonly CheckboxOption[];
  /** Values of the checked options. */
  value: readonly string[];
  onValueChange: (value: string[]) => void;
  className?: string;
};

/** Rows with a line between them and at both ends. */
export const RULED_LIST =
  "flex flex-col divide-y divide-(--aidex-color-border-subtle) border-y border-(--aidex-color-border-subtle)";

/** Multiple choice as a ruled list of checkboxes, matching `ChoiceCardGroup variant="rows"`. */
export function CheckboxGroup({ label, labelVisibility, options, value, onValueChange, className }: CheckboxGroupProps) {
  const toggle = (optionValue: string, checked: boolean) =>
    onValueChange(checked ? [...value, optionValue] : value.filter((item) => item !== optionValue));

  return (
    // `relative` keeps a hidden legend inside the group's scroll container.
    <FieldSet className={cn("relative min-w-0 gap-0", className)}>
      <FieldLegend variant="label" className={cn("mb-(--aidex-space-2) data-[variant=label]:text-(length:--aidex-text-label)", labelClasses(labelVisibility))}>
        {label}
      </FieldLegend>
      <div className={RULED_LIST}>
        {options.map((option) => (
          <div key={option.value} className={cn("flex items-center gap-(--aidex-space-3)", !option.disabled && "hover:bg-foreground/3")}>
            {/* The label fills the row, so the whole line toggles. */}
            <Checkbox
              className="min-w-0 flex-1 px-(--aidex-space-1) py-(--aidex-space-3)"
              label={option.title}
              description={option.description}
              checked={value.includes(option.value)}
              disabled={option.disabled}
              onCheckedChange={(checked) => toggle(option.value, checked)}
            />
            {option.meta ? (
              <span className="shrink-0 pr-(--aidex-space-1) text-(length:--aidex-text-label) whitespace-nowrap text-muted-foreground">
                {option.meta}
              </span>
            ) : null}
          </div>
        ))}
      </div>
    </FieldSet>
  );
}
