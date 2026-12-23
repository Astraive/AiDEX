import { useState } from "react";

export type DisclosureProps = {
  /** Controlled expansion; leave undefined to let the part manage it. */
  expanded?: boolean;
  defaultExpanded?: boolean;
  onExpandedChange?: (expanded: boolean) => void;
};

/** Whether a part is open. The reader decides, unless `expanded` is given. */
export function useDisclosure({ expanded, defaultExpanded = false, onExpandedChange }: DisclosureProps) {
  const [internal, setInternal] = useState(defaultExpanded);
  const open = expanded ?? internal;
  const setOpen = (next: boolean) => {
    if (next === open) return;
    if (expanded === undefined) setInternal(next);
    onExpandedChange?.(next);
  };
  return [open, setOpen] as const;
}
