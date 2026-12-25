import { useCallback, useState } from "react";
import { toAidexError, type AidexError } from "@aidex/client/errors";
import { launchInstalled } from "@aidex/client/installer";

export type Launch = {
  state: "closed" | "opening" | "open";
  error: AidexError | null;
  open: (id: string) => Promise<void>;
  reset: () => void;
};

/** Opens the AiDEX that an install put on its target. */
export function useLaunch(): Launch {
  const [state, setState] = useState<Launch["state"]>("closed");
  const [error, setError] = useState<AidexError | null>(null);

  const open = useCallback(async (id: string) => {
    setState("opening");
    setError(null);
    try {
      await launchInstalled(id);
      setState("open");
    } catch (caught) {
      setError(toAidexError(caught));
      setState("closed");
    }
  }, []);

  const reset = useCallback(() => {
    setState("closed");
    setError(null);
  }, []);

  return { state, error, open, reset };
}
