import type { Ref } from "react";
import { SpaceLookPicker } from "@aidex/ui/components/spaces";
import { TextArea, TextField } from "@aidex/ui/primitives";
import { INSTRUCTIONS_LIMIT, lengthOf, type SpaceDraft } from "./spaceDraft";
import { INSTRUCTIONS_UNUSED } from "./spaceText";

type FieldProps = {
  draft: SpaceDraft;
  onChange: (change: Partial<SpaceDraft>) => void;
  /** Shown under the field, e.g. that the name is taken. */
  error?: string;
  disabled?: boolean;
};

/** The name, the icon and the color. */
export function SpaceIdentityFields({
  draft,
  onChange,
  error,
  disabled,
  nameRef,
}: FieldProps & { nameRef?: Ref<HTMLInputElement> }) {
  return (
    <>
      <TextField
        ref={nameRef}
        label="Name"
        value={draft.name}
        error={error}
        disabled={disabled}
        autoComplete="off"
        onChange={(event) => onChange({ name: event.target.value })}
      />
      <SpaceLookPicker value={draft} onValueChange={({ icon, color }) => onChange({ icon, color })} disabled={disabled} />
    </>
  );
}

export function SpaceInstructionsField({ draft, onChange, error, disabled }: FieldProps) {
  const used = `${lengthOf(draft.instructions).toLocaleString()} of ${INSTRUCTIONS_LIMIT.toLocaleString()} characters`;
  return (
    <TextArea
      label="Instructions"
      rows={6}
      value={draft.instructions}
      hint={`What every thread in the space should know or do. ${INSTRUCTIONS_UNUSED} ${used}.`}
      error={error}
      disabled={disabled}
      onChange={(event) => onChange({ instructions: event.target.value })}
    />
  );
}
