import { useState } from "react";
import {
  CodeDiff,
  Dialog,
  InfoCard,
  List,
  ListRow,
  Markdown,
  Meter,
  Notice,
  SettingRow,
  Terminal,
} from "../../src/components";
import { FolderIcon, SearchIcon } from "../../src/icons";
import {
  Badge,
  Button,
  Card,
  Checkbox,
  Heading,
  IconButton,
  Kbd,
  SearchField,
  Select,
  Stack,
  Switch,
  Tabs,
  Text,
  TextField,
} from "../../src/primitives";

const DIFF = `--- a/limit.ts
+++ b/limit.ts
@@ -1,4 +1,4 @@
 // Turns away a full list.
 export function isFull(count: number) {
-  return count != 10;
+  return count >= limit;
 }
`;

/** The components the apps use today. */
export function Current() {
  const [on, setOn] = useState(true);
  const [tab, setTab] = useState("files");
  const [open, setOpen] = useState(false);
  return (
    <Stack gap={4}>
      <Heading level={2}>Current components</Heading>
      <Stack direction="row" gap={2} align="center" wrap>
        <Button variant="primary">Save</Button>
        <Button variant="tonal">Tonal</Button>
        <Button variant="raised">Raised</Button>
        <Button variant="ghost">Ghost</Button>
        <Button onClick={() => setOpen(true)}>Rename</Button>
        <IconButton label="Search" icon={<SearchIcon />} />
        <Kbd>K</Kbd>
        <Checkbox label="Remember" defaultChecked />
      </Stack>
      <Stack direction="row" gap={2} align="center" wrap>
        <Badge tone="neutral">Neutral</Badge>
        <Badge tone="accent">Accent</Badge>
        <Badge tone="success">Success</Badge>
        <Badge tone="warning">Warning</Badge>
        <Badge tone="danger">Danger</Badge>
      </Stack>
      <Stack direction="row" gap={3} align="end" wrap>
        <TextField label="Name" defaultValue="Notes" />
        <SearchField label="Find" placeholder="Search projects" />
        <Select label="Model" options={[{ value: "local", label: "Local model" }]} defaultValue="local" />
      </Stack>
      <Tabs
        id="current"
        label="Sections"
        items={[
          { value: "files", label: "Files" },
          { value: "changes", label: "Changes", count: 3 },
        ]}
        value={tab}
        onValueChange={setTab}
      />
      <Card>
        <SettingRow
          title="Check for updates"
          description="Looks for a new version once a day."
          control={<Switch label="Check for updates" checked={on} onCheckedChange={setOn} />}
        />
      </Card>
      <InfoCard icon={<FolderIcon />} label="Drive" value="PORTABLE" detail="312 GB free" status={<Badge tone="success">Ready</Badge>} />
      <List aria-label="Projects">
        <ListRow media={<FolderIcon />} title="Website" subtitle="Edited today" selected />
        <ListRow media={<FolderIcon />} title="Notes" subtitle="Edited yesterday" />
      </List>
      <Notice tone="warning" variant="banner">
        The drive is almost full.
      </Notice>
      <Notice tone="danger">The project could not be opened.</Notice>
      <Meter label="Storage" value={82} />
      <Text tone="accent">Accent text</Text>
      <Markdown
        source={"Read the [guide](https://example.com) or run `aidex status`.\n\n- *Italic* and **bold**"}
        onOpenLink={() => {}}
      />
      <Terminal lines={[
          { kind: "command", text: "bun test && git diff HEAD~1 -- src" },
          { kind: "output", text: "12 pass" },
          { kind: "error", text: "1 fail: expected a != b" },
        ]} />
      <CodeDiff fileName="limit.ts" patch={DIFF} />
      <Dialog open={open} title="Rename project" onClose={() => setOpen(false)}>
        <TextField label="New name" />
      </Dialog>
    </Stack>
  );
}
