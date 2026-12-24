import { cn } from "cn";
import type { ComponentPropsWithRef, ReactNode } from "react";
import { InputGroup, InputGroupAddon, InputGroupInput } from "#components/ui/input-group";
import { FieldShell, useFieldIds, type FieldText } from "./FieldShell";

export type TextFieldProps = Omit<ComponentPropsWithRef<"input">, "size"> &
  FieldText & {
    leadingIcon?: ReactNode;
    /** Trailing control such as an `IconButton`; kept outside the label so it stays independently clickable. */
    trailing?: ReactNode;
    shape?: "rounded" | "pill";
    /** `md` (default, 32px at the comfortable density) suits forms; `lg` (36px) suits standalone fields. */
    size?: "md" | "lg";
    /** Applied to the outer wrapper, not the input. */
    className?: string;
  };

/** The box around a one-line input. `PasswordField` draws the same one. */
export const inputBox = ({ size, shape }: Required<Pick<TextFieldProps, "size" | "shape">>) =>
  cn(size === "lg" && "h-(--aidex-control-lg)", shape === "pill" && "rounded-full px-(--aidex-space-0-5)");

/** Fields bring their own clear and reveal buttons, so the ones a browser draws are hidden. */
export const inputText =
  "px-(--aidex-control-pad-x) text-sm [&::-ms-clear]:hidden [&::-ms-reveal]:hidden [&::-webkit-search-cancel-button]:appearance-none [&::-webkit-search-decoration]:appearance-none";

/** The text of a `value` or `defaultValue` prop, which may be a number. */
export const inputValue = (value: TextFieldProps["value"]) => (value === undefined ? undefined : String(value));

/** The icon before the text; pressing it focuses the input. */
export function LeadingIcon({ icon }: { icon: ReactNode }) {
  if (!icon) return null;
  return (
    <InputGroupAddon role={undefined} aria-hidden="true" className="pl-(--aidex-control-pad-x)">
      {icon}
    </InputGroupAddon>
  );
}

/** One-line text input with its label, hint and error. */
export function TextField({
  label,
  labelVisibility,
  hint,
  leadingIcon,
  trailing,
  shape = "rounded",
  size = "md",
  error,
  className,
  id,
  value,
  defaultValue,
  "aria-describedby": describedBy,
  ...inputProps
}: TextFieldProps) {
  const ids = useFieldIds(id, { hint, error }, describedBy);
  return (
    <FieldShell ids={ids} label={label} labelVisibility={labelVisibility} hint={hint} error={error} className={className}>
      <InputGroup role={undefined} className={inputBox({ size, shape })}>
        <InputGroupInput
          {...inputProps}
          value={inputValue(value)}
          defaultValue={inputValue(defaultValue)}
          id={ids.controlId}
          className={inputText}
          aria-invalid={error ? true : inputProps["aria-invalid"]}
          aria-describedby={ids.describedBy}
        />
        <LeadingIcon icon={leadingIcon} />
        {trailing ? (
          <InputGroupAddon role={undefined} align="inline-end" className="py-0">
            {trailing}
          </InputGroupAddon>
        ) : null}
      </InputGroup>
    </FieldShell>
  );
}
