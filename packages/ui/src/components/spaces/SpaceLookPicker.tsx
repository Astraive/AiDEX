"use client";

import { Radio } from "@ui-sdk/react/radio";
import { cn } from "cn";
import { useId, type ReactNode } from "react";
import { RadioGroup } from "#components/ui/radio-group";
import { CheckIcon } from "../../icons/interface";
import { labelClasses } from "../../primitives/FieldShell";
import { SPACE_COLORS, SPACE_ICONS, spaceColorOf, type SpaceLook } from "./spaceLook";

export type SpaceLookPickerProps = {
  value: SpaceLook;
  onValueChange: (value: SpaceLook) => void;
  disabled?: boolean;
};

const RING =
  "grid shrink-0 cursor-pointer place-items-center border-2 border-transparent transition-colors outline-none focus-visible:ring-3 focus-visible:ring-ring/50 data-disabled:cursor-not-allowed data-disabled:opacity-50";

/** The icon and the color of a space, each a set of radios. The icons are drawn in the chosen color. */
export function SpaceLookPicker({ value, onValueChange, disabled = false }: SpaceLookPickerProps) {
  return (
    <div className="flex min-w-0 flex-col gap-(--aidex-space-4)">
      <Choices
        label="Icon"
        value={value.icon}
        onValueChange={(icon) => onValueChange({ ...value, icon })}
        disabled={disabled}
      >
        {Object.entries(SPACE_ICONS).map(([name, { label, Icon }]) => {
          const chosen = name === value.icon;
          return (
            <Radio
              key={name}
              value={name}
              aria-label={label}
              title={label}
              className={cn(
                RING,
                "size-9 rounded-(--aidex-radius-md) text-muted-foreground hover:bg-foreground/5",
                chosen && "border-foreground bg-foreground/5",
              )}
            >
              <Icon size={18} aria-hidden="true" style={chosen ? { color: spaceColorOf(value.color) } : undefined} />
            </Radio>
          );
        })}
      </Choices>
      <Choices
        label="Color"
        value={value.color}
        onValueChange={(color) => onValueChange({ ...value, color })}
        disabled={disabled}
      >
        {Object.entries(SPACE_COLORS).map(([name, { label, css }]) => (
          <Radio
            key={name}
            value={name}
            aria-label={label}
            title={label}
            className={cn(RING, "size-8 rounded-full hover:border-input", name === value.color && "border-foreground hover:border-foreground")}
          >
            <span className="grid size-5 place-items-center rounded-full" style={{ background: css }} aria-hidden="true">
              {name === value.color ? <CheckIcon className="size-3 text-background" strokeWidth={3} /> : null}
            </span>
          </Radio>
        ))}
      </Choices>
    </div>
  );
}

type ChoicesProps = {
  label: string;
  value: string;
  onValueChange: (value: string) => void;
  disabled: boolean;
  children: ReactNode;
};

function Choices({ label, value, onValueChange, disabled, children }: ChoicesProps) {
  const labelId = useId();
  return (
    <div className="flex min-w-0 flex-col gap-(--aidex-space-2)">
      <span id={labelId} className={labelClasses("visible")}>
        {label}
      </span>
      <RadioGroup
        aria-labelledby={labelId}
        value={value}
        disabled={disabled}
        onValueChange={(next) => {
          if (typeof next === "string") onValueChange(next);
        }}
        className="flex w-auto flex-wrap gap-(--aidex-space-1)"
      >
        {children}
      </RadioGroup>
    </div>
  );
}
