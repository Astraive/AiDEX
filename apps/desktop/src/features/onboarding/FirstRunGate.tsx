import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { FocusLayout } from "@aidex/ui/desktop";
import { Container, Text } from "@aidex/ui/primitives";
import { useNavigation } from "../../app/providers/navigation";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { useRpc } from "../../hooks/useRpc";
import { FirstRunContext } from "./FirstRunContext";
import { FirstRunPage } from "./FirstRunPage";
import { dismiss, isDismissed, reopen } from "./progress";

type View = "checking" | "guide" | "app";

/**
 * Shows the first-run guide instead of the workspace while the drive has no thread yet. It decides once:
 * a drive whose threads are all deleted later is not sent back. A drive that cannot be read goes to the
 * workspace, whose screens say why.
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

  useEffect(() => {
    if (view !== "checking" || !list.settled) return;
    setView(reopened.current || list.data?.total_sessions === 0 ? "guide" : "app");
  }, [view, list.settled, list.data]);

  // A link inside the guide (provider settings, say) leaves it for the page it names.
  const shown = useRef(route);
  useEffect(() => {
    if (shown.current === route) return;
    shown.current = route;
    if (view === "guide") {
      dismiss(sessionStorage, drive);
      setView("app");
    }
  }, [route, view, drive]);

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
      {view === "app" ? (
        children
      ) : view === "guide" ? (
        <FirstRunPage
          drive={drive}
          hasThread={(list.data?.total_sessions ?? 0) > 0}
          onClose={close}
          onStarted={(page) => {
            dismiss(sessionStorage, drive);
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
