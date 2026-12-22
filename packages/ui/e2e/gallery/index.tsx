import { createRoot } from "react-dom/client";
import { Container, Grid, Stack } from "../../src/primitives";
import { Current } from "./Current";
import { Settings } from "./Settings";
import { Vendored } from "./Vendored";

createRoot(document.getElementById("root")!).render(
  <Container size="lg">
    <Stack gap={5}>
      <Settings />
      <Grid columns={2} gap={6}>
        <Current />
        <Vendored />
      </Grid>
    </Stack>
  </Container>,
);
