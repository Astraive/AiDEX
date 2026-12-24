import { Notice } from "../../src/components";
import { Badge as VendoredBadge } from "../../src/components/ui/badge";
import { Button as VendoredButton } from "../../src/components/ui/button";
import { Input } from "../../src/components/ui/input";
import { ClipboardCheckIcon } from "../../src/icons";
import { Badge, Button, Card, Heading, IconBadge, Stack, StatusIndicator, Text, TextField } from "../../src/primitives";
import { builtInColors } from "../../src/themes";

/** A surface that keeps the built-in colors, with current and vendored components on it. */
export function Pinned() {
  return (
    <Card aria-label="Approval" role="group" {...builtInColors}>
      <Stack gap={3}>
        <Stack direction="row" gap={2} align="center" wrap>
          <IconBadge tone="accent" icon={<ClipboardCheckIcon />} />
          <Heading level={3}>Allow this once?</Heading>
          {/* Without a color of its own, so it shows the one the surface sets. */}
          <span>rm notes.txt</span>
          <StatusIndicator tone="warning" label="Waiting for you" />
          <Badge tone="danger">Deletes files</Badge>
          <VendoredBadge variant="destructive">Destructive</VendoredBadge>
          <VendoredBadge variant="secondary">Local</VendoredBadge>
        </Stack>
        <Notice tone="warning">This cannot be undone.</Notice>
        <Stack direction="row" gap={2} align="end" wrap>
          <TextField label="Passphrase" defaultValue="hidden" />
          <Input aria-label="Reason" placeholder="Why" />
          <Button variant="outline">Deny</Button>
          <Button variant="primary">Approve once</Button>
          <VendoredButton variant="destructive">Block</VendoredButton>
          <VendoredButton>Allow</VendoredButton>
        </Stack>
        <Text tone="muted">Asked by a tool.</Text>
      </Stack>
    </Card>
  );
}
