import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { FocusLayout } from "@aidex/ui/desktop";
import { Container, Text } from "@aidex/ui/primitives";
import { useNavigation } from "../../app/providers/navigation";
import { useThreads } from "../../app/providers/threads";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { useRpc } from "../../hooks/useRpc";
import { FirstRunContext } from "./FirstRunContext";
import { FirstRunPage } from "./FirstRunPage";
import { dismiss, isDismissed, reopen } from "./progress";

/** `away` is the workspace while a link of the guide is followed. */
type View = "checking" | "guide" | "away" | "app";

/** A drive that has not listed its threads by then opens as it is, without the guide. */
const CHECK_LIMIT_MS = 4000;

/**
 * Shows the first-run guide instead of the workspace while the drive has no thread yet. It decides once:
 * a drive whose threads are all deleted later is not sent back. A drive that cannot be read, or is slow
 * to answer, goes to the workspace, whose screens say why.
 */
export function FirstRunGate({ children }: { children: ReactNode }) {
  const { daemonRunning, driveRoot } = useAidexStatus();
  const { route, navigate } = useNavigation();
  const drive = driveRoot ?? "";
  const [view, setView] = useState<View>(() =>
    !daemonRunning || !drive || isDismissed(sessionStorage, drive) ? "app" : "checking",
  );
  // Every thread, archived ones included.
  const list = useRpc("conversation.list", { limit: 1 }, { enabled: view !== "app" });
  const reopened = useRef(false);
  // The first message was handed over; setup is over once its thread exists.
  const starting = useRef(false);
  const threadCount = useThreads().threads.items?.length ?? 0;

  useEffect(() => {
    if (!starting.current || !threadCount) return;
    starting.current = false;
    dismiss(sessionStorage, drive);
  }, [threadCount, drive]);

  // A stopped daemon never settles the listing.
  useEffect(() => {
    if (view !== "checking") return;
    if (!daemonRunning) {
      setView("app");
      return;
    }
    const limit = setTimeout(() => setView("app"), CHECK_LIMIT_MS);
    return () => clearTimeout(limit);
  }, [view, daemonRunning]);

  useEffect(() => {
    if (view !== "checking" || !list.settled) return;
    setView(reopened.current || list.data?.total_sessions === 0 ? "guide" : "app");
  }, [view, list.settled, list.data]);

  // A link inside the guide (provider settings, say) leaves it for the page it names. The start screen
  // leads back into it.
  const shown = useRef(route);
  const refetch = list.refetch;
  useEffect(() => {
    if (shown.current === route) return;
    shown.current = route;
    const start = (route.page === "chat" || route.page === "agent") && !("id" in route && route.id);
    if (view === "guide") setView("away");
    else if (view === "away" && start) {
      refetch();
      setView("guide");
    }
  }, [route, view, refetch]);

  const close = useCallback(() => {
    dismiss(sessionStorage, drive);
    setView("app");
    navigate({ page: "chat" });
  }, [drive, navigate]);
  const open = useCallback(() => {
    reopen(sessionStorage, drive);
    reopened.current = true;
    setView("checking");
  }, [drive]);
  const value = useMemo(() => ({ reopen: open }), [open]);

  return (
    <FirstRunContext.Provider value={value}>
      {view === "app" || view === "away" ? (
        children
      ) : view === "guide" ? (
        <FirstRunPage
          drive={drive}
          hasThread={(list.data?.total_sessions ?? 0) > 0}
          onClose={close}
          onStarted={(page) => {
            starting.current = true;
            setView("app");
            navigate({ page });
          }}
        />
      ) : (
        <FocusLayout>
          <Container size="sm" verticallyCentered>
            <Text tone="secondary" role="status">
              Opening your drive…
            </Text>
          </Container>
        </FocusLayout>
      )}
    </FirstRunContext.Provider>
  );
}
