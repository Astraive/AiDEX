import { BotIcon, LayersIcon, SlidersIcon } from "@aidex/ui/icons";
import { IconButton } from "@aidex/ui/primitives";
import type { ThreadDialog } from "../dialogs/ThreadDialogs";
import { canContinueAsAgent } from "./modes";
import type { ThreadSetup } from "./useThreadSetup";

type Props = { setup: ThreadSetup; isDisabled: boolean; onOpen: (dialog: ThreadDialog) => void };

/** Beside the title of a thread. */
export function ThreadActions({ setup, isDisabled, onOpen }: Props) {
  if (!setup.threadId) return null;
  return (
    <>
      {canContinueAsAgent(setup) ? (
        <IconButton
          size="sm"
          label="Continue as Agent"
          icon={<BotIcon />}
          aria-haspopup="dialog"
          disabled={isDisabled}
          onClick={() => onOpen({ name: "continue" })}
        />
      ) : null}
      <IconButton
        size="sm"
        label="Conversation settings"
        icon={<SlidersIcon />}
        aria-haspopup="dialog"
        disabled={!setup.conversation}
        onClick={() => onOpen({ name: "settings" })}
      />
      <IconButton
        size="sm"
        label="Artifacts"
        icon={<LayersIcon />}
        aria-haspopup="dialog"
        onClick={() => onOpen({ name: "artifacts", artifact: null })}
      />
    </>
  );
}
