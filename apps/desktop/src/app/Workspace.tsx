import { useCallback, useState } from "react";
import { ChatsProvider } from "../features/chat/chats/ChatsProvider";
import { ProviderCatalogProvider } from "../features/model-manager/catalog/ProviderCatalog";
import { FirstRunGate } from "../features/onboarding/FirstRunGate";
import { MainLayout } from "../layouts/MainLayout";
import { viewOf } from "../lib/places";
import { screenKeyOf } from "../lib/routes";
import { VaultLockProvider } from "../services/VaultLockProvider";
import { pages } from "./features";
import { AppearanceProvider } from "./providers/appearance";
import { NavigationProvider, useNavigation } from "./providers/navigation";
import { PreferencesProvider, usePreferences } from "./providers/preferences";
import { ThreadsProvider } from "./providers/threads";
import { ToastProvider } from "./providers/toast";

/**
 * The signed-in workspace: providers plus the route-driven shell. `VaultLockProvider` follows vault
 * locks for every query below it, so a lock from outside the app clears what screens decrypted.
 */
export function Workspace() {
  return (
    <VaultLockProvider>
      <NavigationProvider initialRoute={{ page: "chat" }}>
        <PreferencesProvider>
          <AppearanceProvider>
            <ToastProvider>
              <ProviderCatalogProvider>
                <ThreadsProvider>
                  <ChatsProvider>
                    <WorkspaceScreens />
                  </ChatsProvider>
                </ThreadsProvider>
              </ProviderCatalogProvider>
            </ToastProvider>
          </AppearanceProvider>
        </PreferencesProvider>
      </NavigationProvider>
    </VaultLockProvider>
  );
}

function WorkspaceScreens() {
  const { route, navigate } = useNavigation();
  const { setPendingPrompt, setPendingWorkspaceId } = usePreferences();
  // An empty thread starts over, draft and project included, each time the user asks for a new one.
  const [started, setStarted] = useState(0);

  const startNewSession = useCallback(
    (projectId?: string) => {
      setPendingPrompt(null);
      setPendingWorkspaceId(projectId ?? null);
      navigate({ page: projectId ? "agent" : "chat" });
      setStarted((count) => count + 1);
    },
    [navigate, setPendingPrompt, setPendingWorkspaceId],
  );

  const Page = pages[route.page];
  const emptyThread = viewOf(route) === "thread" && !route.id;
  return (
    <FirstRunGate>
      <MainLayout onNewSession={startNewSession}>
        {/* Keyed by screen so local state resets when the same page opens another workspace, agent, or model. */}
        <Page key={emptyThread ? `${screenKeyOf(route)}:${started}` : screenKeyOf(route)} />
      </MainLayout>
    </FirstRunGate>
  );
}
