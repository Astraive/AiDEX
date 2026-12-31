import type { SessionDetail } from "@aidex/client/dto/sessions";
import { toAidexError } from "@aidex/client/errors";
import { call } from "@aidex/client/rpc";

/** The thread as it is now, with its last message only, or undefined when it is not on the drive any more. */
export const findThread = (id: string): Promise<SessionDetail | undefined> =>
  call("conversation.get", { id, message_limit: 1 }).catch((caught: unknown) => {
    if (toAidexError(caught).is("not_found")) return undefined;
    throw caught;
  });
