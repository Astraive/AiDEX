import { useEffect, useRef, useState } from "react";
import { usePreferences } from "../../../app/providers/preferences";
import type { ThreadSetup } from "./useThreadSetup";

/**
 * The message another screen handed over. In a new thread it is sent by itself, once the model that was
 * chosen for new threads is ready and its project is known; never with whatever model happens to be there.
 */
export function useArrivalPrompt({ threadId, resolved, mode, workspaceId, project }: ThreadSetup, send: (text: string) => void) {
  const preferences = usePreferences();
  const [prompt] = useState(() => preferences.pendingPrompt);
  const isSent = useRef(false);

  // Taken: the next new thread starts empty.
  useEffect(() => {
    preferences.setPendingPrompt(null);
    preferences.setPendingWorkspaceId(null);
  }, []);

  const isReady =
    !threadId &&
    preferences.loaded &&
    resolved.state === "ready" &&
    (workspaceId ? project !== undefined : mode === "chat");
  useEffect(() => {
    if (!prompt || !isReady || isSent.current) return;
    isSent.current = true;
    send(prompt);
  }, [prompt, isReady]);
}
