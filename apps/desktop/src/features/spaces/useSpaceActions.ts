import { useMemo } from "react";
import type { SpaceSummary } from "@aidex/client/dto/spaces";
import { toAidexError } from "@aidex/client/errors";
import { call } from "@aidex/client/rpc";
import { useThreads } from "../../app/providers/threads";
import { useToast } from "../../app/providers/toast";
import { spaceProblem } from "./spaceText";

export type SpaceActions = {
  /** Puts it out of the sidebar and offers to undo that for as long as the toast shows. */
  archive: (space: SpaceSummary) => void;
  restore: (space: SpaceSummary) => void;
};

/** `onRemoved` hears of a space that is about to leave the list that shows it. */
export function useSpaceActions(onRemoved?: (id: string) => void): SpaceActions {
  const { refresh } = useThreads();
  const notify = useToast();
  return useMemo(() => {
    const change = async ({ id }: SpaceSummary, archived: boolean): Promise<boolean> => {
      try {
        await call("space.archive", { id, archived });
        return true;
      } catch (caught) {
        notify(spaceProblem(toAidexError(caught)), "danger");
        return false;
      } finally {
        refresh();
      }
    };
    return {
      archive: async (space) => {
        onRemoved?.(space.id);
        if (await change(space, true))
          notify(`Archived: ${space.name}. Its threads are back under Projects and Chats.`, "info", {
            label: "Undo",
            onAction: () => void change(space, false),
          });
      },
      restore: async (space) => {
        onRemoved?.(space.id);
        if (await change(space, false)) notify(`Restored: ${space.name}`);
      },
    };
  }, [refresh, notify, onRemoved]);
}
