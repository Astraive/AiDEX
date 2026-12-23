import { Grid, Heading, Stack } from "../../../src/primitives";
import { Composing } from "./Composing";
import { Messages } from "./Messages";
import { Progress } from "./Progress";
import { Requests } from "./Requests";

/** Every chat part in the states it can have. */
export default function Chat() {
  return (
    <Stack gap={5}>
      <Heading level={1}>Chat</Heading>
      <Grid columns={2} gap={6}>
        <Stack gap={6}>
          <Messages />
          <Progress />
          <Composing />
        </Stack>
        <Stack gap={6}>
          <Requests />
        </Stack>
      </Grid>
    </Stack>
  );
}
