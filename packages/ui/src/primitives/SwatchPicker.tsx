"use client";

import { Radio } from "@ui-sdk/react/radio";
import { cn } from "cn";
import { useId } from "react";
import { RadioGroup } from "#components/ui/radio-group";
import { CheckIcon } from "../icons/interface";
import { labelClasses } from "./FieldShell";

export type Swatch = { value: string; label: string };

export type SwatchPickerProps = {
  label: string;
  labelVisibility?: "visible" | "hidden";
  /** Colors as CSS hex values. */
  swatches: readonly Swatch[];
  value: string;
  onValueChange: (value: string) => void;
  /** Adds a native color input for any custom color. */
  allowCustom?: boolean;
  customLabel?: string;
  className?: string;
};

const RING =
  "relative grid size-7 shrink-0 cursor-pointer place-items-center rounded-full border-2 border-transparent transition-colors outline-none hover:border-input focus-visible:ring-3 focus-visible:ring-ring/50 has-[:focus-visible]:ring-3 has-[:focus-visible]:ring-ring/50";
const CHOSEN = "border-foreground hover:border-foreground";

/** Color choice from preset swatches, with an optional custom color. Swatches are radios named by `label`. */
export function SwatchPicker({
  label,
  labelVisibility = "hidden",
  swatches,
  value,
  onValueChange,
  allowCustom = false,
  customLabel = "Custom color",
  className,
}: SwatchPickerProps) {
  const labelId = useId();
  const chosen = swatches.find((swatch) => swatch.value.toLowerCase() === value.toLowerCase());
  return (
    // `relative` keeps a hidden label inside the picker's scroll container.
    <div className={cn("relative flex flex-wrap items-center gap-2", className)}>
      <span id={labelId} className={labelClasses(labelVisibility)}>
        {label}
      </span>
      <RadioGroup
        aria-labelledby={labelId}
        value={chosen?.value ?? null}
        onValueChange={(next) => {
          if (next !== null) onValueChange(next);
        }}
        className="flex w-auto flex-wrap gap-2"
      >
        {swatches.map((swatch) => (
          <Radio
            key={swatch.value}
            value={swatch.value}
            aria-label={swatch.label}
            title={swatch.label}
            className={cn(RING, swatch === chosen && CHOSEN)}
          >
            {/* The swatch color is data, not theme, so it is set inline. */}
            <span className="grid size-5 place-items-center rounded-full" style={{ background: swatch.value }} aria-hidden="true">
              {swatch === chosen ? <CheckIcon className="size-3 text-primary-foreground" strokeWidth={2.5} /> : null}
            </span>
          </Radio>
        ))}
      </RadioGroup>
      {allowCustom ? (
        <label className={cn(RING, !chosen && CHOSEN)} title={customLabel}>
          <input
            type="color"
            value={value}
            aria-label={customLabel}
            className="size-5 cursor-pointer rounded-full border-0 bg-transparent p-0 outline-none [&::-webkit-color-swatch]:rounded-full [&::-webkit-color-swatch]:border [&::-webkit-color-swatch]:border-input [&::-webkit-color-swatch-wrapper]:p-0"
            onChange={(event) => onValueChange(event.target.value)}
          />
        </label>
      ) : null}
    </div>
  );
}
