import { cn } from "cn";
import type { ComponentPropsWithRef } from "react";
import { Switch as BaseSwitch } from "#components/ui/switch";
import { EASED } from "./touchTarget";

export type SwitchProps = Omit<ComponentPropsWithRef<"button">, "role" | "type" | "value" | "onChange" | "children"> & {
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
  /** Accessible name when no visible `<label htmlFor>` points at this switch. */
  label?: string;
};

/** On/off toggle with switch semantics; changes apply immediately. */
export function Switch({ checked, onCheckedChange, label, className, ...props }: SwitchProps) {
  return (
    <BaseSwitch
      aria-label={label}
      {...props}
      checked={checked}
      onCheckedChange={(next) => onCheckedChange(next)}
      className={cn(EASED, "cursor-pointer", className)}
    />
  );
}
