import { useState } from "react";
import { SpaceHeader, SpaceIcon, SpaceInstructions, SpaceLookPicker, type SpaceLook } from "../../src/components/spaces";
import { List, ListRow } from "../../src/components/data";
import { SettingsSection } from "../../src/components/settings";
import { Badge, Button, Stack } from "../../src/primitives";

const COLORS = ["accent", "chart-1", "chart-2", "chart-3", "chart-4", "chart-5", "chart-6"];

/** What the pages of a space are built from. */
export function Spaces() {
  const [look, setLook] = useState<SpaceLook>({ icon: "layers", color: "accent" });
  return (
    <Stack gap={5} data-section="spaces">
      <SpaceHeader
        {...look}
        name="Product launch"
        description="Threads in a space share its instructions and defaults."
        status={<Badge>Archived</Badge>}
        actions={<Button size="sm">Add threads</Button>}
      />
      <SpaceLookPicker value={look} onValueChange={setLook} />
      <SettingsSection title="Instructions" titleLevel={2}>
        <SpaceInstructions text={"Write for customers, not for engineers.\nUse short sentences.\n".repeat(6)} />
      </SettingsSection>
      <List aria-label="Colors">
        {COLORS.map((color) => (
          <ListRow key={color} media={<SpaceIcon icon="from-another-build" color={color} />} title={color} />
        ))}
      </List>
    </Stack>
  );
}
