"use client";

import { PasswordInput, PasswordInputControl, PasswordInputToggle } from "@ui-sdk/react/password-input";
import { cn } from "cn";
import { useState } from "react";
import { InputGroup, InputGroupAddon } from "#components/ui/input-group";
import { EyeIcon, EyeOffIcon } from "../icons/actions";
import { FieldShell, useFieldIds } from "./FieldShell";
import { IconButton } from "./IconButton";
import { inputBox, inputText, inputValue, LeadingIcon, type TextFieldProps } from "./TextField";

export type PasswordFieldProps = Omit<
  TextFieldProps,
  "type" | "trailing" | "spellCheck" | "autoCapitalize" | "autoCorrect"
> & {
  /** Name of the reveal toggle; its pressed state says whether the value is shown. */
  revealLabel?: string;
};

/**
 * Secret input with a reveal toggle. The value goes to `onChange` and nowhere else: it is never logged,
 * spell-checked or corrected, and the browser is never asked to fill it in, so `autoComplete` only tells a
 * new secret (`new-password`) from any other. A shown value is hidden again when its form is submitted or
 * the page goes away, and pressing the toggle leaves the caret where it was.
 */
export function PasswordField({
  label,
  labelVisibility,
  hint,
  leadingIcon,
  error,
  shape = "rounded",
  size = "md",
  revealLabel = "Show password",
  className,
  id,
  value,
  defaultValue,
  name,
  form,
  required,
  disabled,
  readOnly,
  autoComplete,
  "aria-describedby": describedBy,
  ...inputProps
}: PasswordFieldProps) {
  const ids = useFieldIds(id, { hint, error }, describedBy);
  const [visible, setVisible] = useState(false);
  return (
    <FieldShell ids={ids} label={label} labelVisibility={labelVisibility} hint={hint} error={error} className={className}>
      <PasswordInput
        value={inputValue(value)}
        defaultValue={inputValue(defaultValue)}
        name={name}
        form={form}
        required={required}
        disabled={disabled}
        readOnly={readOnly}
        autoComplete={autoComplete === "new-password" ? "new-password" : "off"}
        visible={visible}
        onVisibleChange={setVisible}
        render={<InputGroup role={undefined} className={inputBox({ size, shape })} />}
      >
        <PasswordInputControl
          {...inputProps}
          id={ids.controlId}
          aria-invalid={error ? true : inputProps["aria-invalid"]}
          aria-describedby={ids.describedBy}
          // The group's focus and invalid styles find its control by this slot.
          // Shown, it is a text field; `data-secret` still tells that keys typed here are no shortcuts.
          render={<input data-slot="input-group-control" data-secret />}
          className={cn("h-full min-w-0 flex-1 bg-transparent outline-none placeholder:text-muted-foreground", inputText)}
        />
        <LeadingIcon icon={leadingIcon} />
        <InputGroupAddon role={undefined} align="inline-end" className="py-0">
          <PasswordInputToggle
            render={<IconButton size="sm" label={revealLabel} icon={visible ? <EyeOffIcon /> : <EyeIcon />} />}
          />
        </InputGroupAddon>
      </PasswordInput>
    </FieldShell>
  );
}
