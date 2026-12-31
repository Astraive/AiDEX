// What the screens of the spaces say, as pure functions of what AiDEX Core answers.
import type { SpaceRefusal } from "@aidex/client/dto/spaces";
import type { AidexError } from "@aidex/client/errors";

/** What a space does for its threads, and what it does not. */
export const SPACE_PURPOSE =
  "A space keeps related threads together, with shared instructions and defaults. It gives them no access to files.";

/** Core saves the instructions of a space, but no run reads them yet. */
export const INSTRUCTIONS_UNUSED = "Threads do not use these instructions yet.";

export const countThreads = (count: number): string => (count === 1 ? "1 thread" : `${count.toLocaleString()} threads`);

/** Why AiDEX Core refused, if it says so in a way a screen can act on. */
export function refusalOf({ data }: AidexError): SpaceRefusal | undefined {
  return typeof data === "object" && data !== null && "reason" in data ? (data.reason as SpaceRefusal) : undefined;
}

const REFUSALS: Partial<Record<SpaceRefusal, string>> = {
  name_taken: "Another space has this name. Choose a different one.",
  too_many_spaces: "This drive already has 500 spaces. Delete one you no longer need first.",
  space_changed: "The space was changed in another window since you opened it.",
  confirmation_required: "The threads in this space changed. Check again before you delete them.",
  run_active: "A thread that is working or waiting for you cannot change spaces. Try again once it has stopped.",
  unreadable: "This space cannot be read. It is damaged, or a newer version of AiDEX saved it.",
};

/** In words for the user; a refusal without words of its own keeps those of AiDEX Core. */
export function spaceProblem(error: AidexError): string {
  const refusal = refusalOf(error);
  return (refusal && REFUSALS[refusal]) ?? error.message;
}
