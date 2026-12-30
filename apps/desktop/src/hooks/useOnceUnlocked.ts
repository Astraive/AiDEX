import { useRef } from "react";
import { call } from "@aidex/client/rpc";
import { usePoll } from "./usePoll";

/** How often a locked window asks whether the drive was unlocked. */
const ASK_AGAIN_MS = 3000;

/**
 * Calls `read` once the drive is unlocked again, wherever that happened, while `isLocked` says that a read
 * was refused. Only `vault.status` is asked for by the clock, which reads no records. It asks for the state
 * rather than waiting for a change, since the vault can be locked and unlocked while nothing listens.
 */
export function useOnceUnlocked(isLocked: boolean, read: () => void): void {
  const isAsking = useRef(false);
  const ask = () => {
    if (isAsking.current) return;
    isAsking.current = true;
    call("vault.status")
      .then(({ state }) => {
        if (state === "unlocked") read();
      })
      .catch(() => undefined)
      .finally(() => {
        isAsking.current = false;
      });
  };
  usePoll(ask, ASK_AGAIN_MS, { enabled: isLocked });
}
