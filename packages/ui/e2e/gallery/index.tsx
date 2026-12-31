import { lazy, Suspense, type ComponentType } from "react";
import { createRoot } from "react-dom/client";
import { Container, Grid, Stack } from "../../src/primitives";
import { Controls } from "./Controls";
import { Current } from "./Current";
import { Data } from "./Data";
import { Overlays } from "./Overlays";
import { Pinned } from "./Pinned";
import { Settings } from "./Settings";
import { Shell } from "./Shell";
import { Spaces } from "./Spaces";
import { Vendored } from "./Vendored";

/** Pages for one part of the package, opened by their address, e.g. `/#controls`; the rest share the first one. */
const pages: Record<string, ComponentType> = {
  "#controls": Controls,
  "#overlays": Overlays,
  "#shell": Shell,
  "#spaces": Spaces,
  "#chat": lazy(() => import("./chat/Chat")),
  "#transcript": lazy(() => import("./chat/Transcript")),
};
const Page = pages[location.hash];

createRoot(document.getElementById("root")!, {
  // An error that a component handles by itself is not a failure of the page.
  onCaughtError: () => {},
}).render(
  Page === Shell ? (
    // The desktop frame takes the whole width of the window.
    <>
      <Settings />
      <Shell />
    </>
  ) : (
    <Container size="lg">
      <Stack gap={5}>
        <Settings />
        {Page ? (
          <Suspense>
            <Page />
          </Suspense>
        ) : (
          <>
            <Grid columns={2} gap={6}>
              <Current />
              <Vendored />
            </Grid>
            <Data />
            <Pinned />
          </>
        )}
      </Stack>
    </Container>
  ),
);
