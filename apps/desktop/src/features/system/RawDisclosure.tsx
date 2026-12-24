import { useState, type ReactNode } from "react";
import { ChevronDownIcon, ChevronRightIcon } from "@aidex/ui/icons";
import { Button, Collapsible, CollapsiblePanel, CollapsibleTrigger, Stack } from "@aidex/ui/primitives";

/** Technical detail (a raw request or result) behind a button, closed unless it is needed to decide. */
export function RawDisclosure({
  label,
  defaultOpen = false,
  children,
}: {
  label: string;
  defaultOpen?: boolean;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(defaultOpen);
  return (
    <Collapsible open={open} onOpenChange={(next) => setOpen(next)}>
      <Stack gap={2}>
        <Stack direction="row">
          <CollapsibleTrigger
            render={<Button variant="ghost" icon={open ? <ChevronDownIcon /> : <ChevronRightIcon />} />}
          >
            {label}
          </CollapsibleTrigger>
        </Stack>
        <CollapsiblePanel>{children}</CollapsiblePanel>
      </Stack>
    </Collapsible>
  );
}
