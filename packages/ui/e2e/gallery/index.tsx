import type { ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { Container, Grid, Stack } from "../../src/primitives";
import { Controls } from "./Controls";
import { Current } from "./Current";
import { Data } from "./Data";
import { Overlays, Shell } from "./Overlays";
import { Settings } from "./Settings";
import { Vendored } from "./Vendored";

/** Pages for one part of the package, opened by their address, e.g. `/#controls`; the rest share the first one. */
const pages: Record<string, () => ReactNode> = { "#controls": Controls, "#overlays": Overlays, "#shell": Shell };
const Page = pages[location.hash];

createRoot(document.getElementById("root")!).render(
  <Container size="lg">
    <Stack gap={5}>
      <Settings />
      {Page ? (
        <Page />
      ) : (
        <>
          <Grid columns={2} gap={6}>
            <Current />
            <Vendored />
          </Grid>
          <Data />
        </>
      )}
    </Stack>
  </Container>,
);
