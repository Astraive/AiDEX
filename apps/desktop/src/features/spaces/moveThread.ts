import type { SessionSummary } from "@aidex/client/dto/sessions";
import { toAidexError } from "@aidex/client/errors";
import { call } from "@aidex/client/rpc";
import { spaceProblem } from "./spaceText";

/** Moves a thread into a space, or out of the one it is in. Fails with words for the user. */
export async function moveThread(
  { id, space_id }: Pick<SessionSummary, "id"> & { space_id?: string },
  target: string | undefined,
): Promise<void> {
  if (target === space_id) return;
  try {
    if (target !== undefined) await call("space.add_conversation", { space_id: target, session_id: id });
    else if (space_id !== undefined) await call("space.remove_conversation", { space_id, session_id: id });
  } catch (caught) {
    throw new Error(spaceProblem(toAidexError(caught)));
  }
}
