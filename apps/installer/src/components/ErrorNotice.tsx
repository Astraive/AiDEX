import { useState } from "react";
import { CodeBlock, Notice } from "@aidex/ui/components";
import { ChevronDownIcon, ChevronRightIcon } from "@aidex/ui/icons";
import { Button, Collapsible, CollapsiblePanel, CollapsibleTrigger, Stack } from "@aidex/ui/primitives";
import type { SetupErrorPayload } from "@aidex/client/dto/installer";
import type { AidexError } from "@aidex/client/errors";
import { formatBytes } from "@aidex/client/format";

type Props = {
  error: Pick<AidexError | SetupErrorPayload, "message" | "data">;
  /** For an error that was there when the step opened, and is not news. */
  quiet?: boolean;
};

/** A sentence about what went wrong, the space that is missing, and the exact cause on demand. */
export function ErrorNotice({ error, quiet = false }: Props) {
  const [open, setOpen] = useState(false);
  const { detail, required_bytes, available_bytes } = (error.data ?? {}) as Partial<SetupErrorPayload["data"]>;
  const space =
    required_bytes != null && available_bytes != null
      ? ` It needs ${formatBytes(required_bytes)}, but ${formatBytes(available_bytes)} is free.`
      : "";
  return (
    <Stack gap={2}>
      <Notice tone="danger" variant="banner" role={quiet ? undefined : "alert"}>
        {error.message}
        {space}
      </Notice>
      {detail ? (
        <Collapsible open={open} onOpenChange={(next) => setOpen(next)}>
          <Stack gap={2}>
            <Stack direction="row">
              <CollapsibleTrigger
                render={<Button variant="ghost" size="sm" icon={open ? <ChevronDownIcon /> : <ChevronRightIcon />} />}
              >
                Technical details
              </CollapsibleTrigger>
            </Stack>
            <CollapsiblePanel>
              <CodeBlock code={detail} wrap />
            </CollapsiblePanel>
          </Stack>
        </Collapsible>
      ) : null}
    </Stack>
  );
}
