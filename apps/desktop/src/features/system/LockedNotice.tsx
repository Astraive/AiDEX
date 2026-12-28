import type { ReactNode } from "react";
import { Notice } from "@aidex/ui/components";
import { LockOpenIcon } from "@aidex/ui/icons";
import { Button, Stack, Text } from "@aidex/ui/primitives";
import { openUnlockScreen } from "../../lib/unlockScreen";

/** Says what cannot be shown while the drive is locked, and leads to the screen that unlocks it. */
export function LockedNotice({ children }: { children: ReactNode }) {
  return (
    <Notice tone="warning">
      <Stack gap={3} align="start">
        <Text as="span">{children}</Text>
        <Button variant="outline" size="md" icon={<LockOpenIcon />} onClick={openUnlockScreen}>
          Go to unlock
        </Button>
      </Stack>
    </Notice>
  );
}
