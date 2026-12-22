import { useState } from "react";
import {
  ArtifactCard,
  AsyncView,
  BarChart,
  DangerAction,
  DangerZone,
  DataTable,
  EmptyState,
  EntityCard,
  InfoCard,
  InlineError,
  KeyValueList,
  List,
  ListRow,
  MediaItem,
  Meter,
  Notice,
  ProviderRow,
  ProviderTile,
  SegmentedMeter,
  SettingRow,
  SettingsSection,
  Skeleton,
  StatTile,
} from "../../src/components";
import { FolderIcon, SearchIcon } from "../../src/icons";
import { Badge, Button, Grid, Heading, Stack, StatusIndicator, Switch } from "../../src/primitives";

const LONG = "A project with a very long name that has to wrap onto a second line at narrow widths";
const PATH = "drive/projects/an-unbroken-identifier_0123456789_abcdefghijklmnopqrstuvwxyz_0123456789";

function Settings() {
  const [on, setOn] = useState(false);
  return (
    <SettingsSection title="Updates" description="How this drive stays current." icon={<SearchIcon />} actions={<Button size="sm">Check now</Button>}>
      <div>
        <SettingRow
          title="Install automatically"
          description="Installs a new version when AiDEX next starts."
          controlId="auto-install"
          control={<Switch id="auto-install" checked={on} onCheckedChange={setOn} />}
          reset={on ? { label: "Reset install setting", onReset: () => setOn(false) } : undefined}
        />
        <SettingRow title={LONG} description={PATH} control={<Button>Choose folder</Button>} />
      </div>
      <EntityCard title="Nightly build" subtitle="Preview" footer={<Button size="sm">Release notes</Button>} />
    </SettingsSection>
  );
}

/** Data, feedback and settings components, with long text and every state of a read. */
export function Data() {
  const [selected, setSelected] = useState("a");
  return (
    <section aria-label="Data, feedback and settings">
      <Stack gap={4}>
        <Heading level={2}>Data, feedback and settings</Heading>
        <Grid columns={3} gap={3}>
          <StatTile label="Speed" value="42.1" hint="Tokens per second" tone="success" statusLabel="Good" />
          <StatTile label="Memory" value="14 GB" hint="Nearly all in use" tone="warning" statusLabel="Warning" />
          <StatTile label="Failed runs" value="3" hint={PATH} tone="danger" statusLabel="Problem" icon={<FolderIcon />} />
        </Grid>
        <Grid columns={2} gap={3}>
          <EntityCard media={<FolderIcon />} title={LONG} subtitle={PATH} badges={<Badge tone="success">Ready</Badge>} description="Reads and edits files in one folder." footer={<Button size="sm">Details</Button>} onSelect={() => {}} />
          <EntityCard title="Reviewer" subtitle="Local" selected description="Checks changes before they land." />
        </Grid>
        <ArtifactCard name={`${PATH}.md`} kind="document" size={2048} createdLabel="2 min ago" detail="Markdown" onOpen={() => {}} actions={<Button size="sm">Download</Button>} />
        <InfoCard icon={<SearchIcon />} label="Graphics" value={PATH} detail="8 GB of video memory" status={<Badge tone="warning">Slow</Badge>} />
        <MediaItem media={<FolderIcon />} title={LONG} description="Stored on this drive." trailing={<StatusIndicator tone="success" label="Running" />} />
        <List aria-label="Sessions">
          <ListRow media={<FolderIcon />} title={LONG} subtitle={PATH} meta={["12 files", "Yesterday"]} selected onSelect={() => {}} />
          <ListRow media={<FolderIcon />} title="Notes" subtitle="Edited yesterday" meta={["3 files", "Today"]} trailing={<Button size="sm">Archive</Button>} />
        </List>
        <List aria-label="Providers">
          <ProviderRow brand="anthropic" title="Anthropic" version="1.2.0" headline="Available" tone="success" selected={selected === "a"} onSelect={() => setSelected("a")} />
          <ProviderRow brand="openai" title="OpenAI" headline="Not signed in" detail={LONG} tone="warning" selected={selected === "b"} onSelect={() => setSelected("b")} />
          <ProviderRow brand="ollama" title="Ollama" version="0.9.1" headline="Turned off" detail="Turn it on to use local models" tone="neutral" disabled badges={<Badge tone="neutral">Off</Badge>} selected={selected === "c"} onSelect={() => setSelected("c")} trailing={<Switch label="Use Ollama" checked={false} onCheckedChange={() => {}} />} />
          <ProviderRow brand="google" title="Google" headline="Could not connect" tone="danger" disabled selected={false} onSelect={() => {}} />
        </List>
        <Grid columns={3} gap={3}>
          <ProviderTile brand="anthropic" name="Anthropic" description="Claude models with an API key." selected onSelect={() => {}} />
          <ProviderTile brand="openai" name="OpenAI" description={LONG} badges={<Badge tone="neutral">API key</Badge>} onSelect={() => {}} />
          <ProviderTile brand="ollama" name="Ollama" description="Not available offline." disabled onSelect={() => {}} />
        </Grid>
        <DataTable
          caption="Models"
          columns={[
            { key: "name", header: "Name", rowHeader: true },
            { key: "size", header: "Size", align: "end" },
            { key: "where", header: "Location" },
          ]}
          rows={[
            { name: "Small model", size: "4 GB", where: PATH },
            { name: LONG, size: "12 GB", where: "This drive" },
          ]}
          rowKey={(row) => row.name}
        />
        <KeyValueList items={[{ label: "Version", value: "1.4.0" }, { label: "Folder", value: PATH }]} />
        <Meter label="Drive space" value={40} valueText="400 GB of 1 TB" />
        <Meter label="Memory use" value={80} />
        <Meter label={LONG} value={96} />
        <SegmentedMeter label="Drive storage" max={1000} valueText="640 GB of 1 TB used" remainderLabel="Free" segments={[{ label: "Models", value: 420 }, { label: "Projects", value: 180 }, { label: "Cache", value: 40 }]} />
        <BarChart caption="Tokens per second" unit="tok/s" data={[{ label: "Small", value: 62, highlight: true }, { label: "Medium", value: 31 }, { label: PATH, value: 12 }]} />
        <Settings />
        <DangerZone description="These cannot be undone.">
          <DangerAction title="Delete project" description="Removes its sessions and files from this drive." actionLabel="Delete project" onAction={() => {}} />
          <DangerAction title="Erase the vault" description={LONG} actionLabel="Erase vault" onAction={() => {}} />
        </DangerZone>
        <Notice>Files stay on this drive.</Notice>
        <Notice tone="success" variant="banner">The project was saved.</Notice>
        <Notice tone="warning" variant="banner">{PATH}</Notice>
        <Notice tone="danger" variant="banner">The project could not be saved.</Notice>
        <InlineError onRetry={() => {}}>The list could not be refreshed.</InlineError>
        <Grid columns={2} gap={3}>
          <AsyncView data={undefined as string[] | undefined} loading empty={null}>{() => null}</AsyncView>
          <Skeleton lines={2} />
          <AsyncView data={[] as string[]} empty={<EmptyState icon={<FolderIcon />} title="No projects yet" description="Add a folder to start." actions={<Button variant="primary">Add folder</Button>} />}>{() => null}</AsyncView>
          <AsyncView data={[] as string[]} error="The service did not answer." onRetry={() => {}} empty={null}>{() => null}</AsyncView>
          <AsyncView data={undefined as string[] | undefined} locked empty={null}>{() => null}</AsyncView>
          <AsyncView data={undefined as string[] | undefined} offline onRetry={() => {}} empty={null}>{() => null}</AsyncView>
        </Grid>
        <AsyncView data={["Website"]} error="The service did not answer." onRetry={() => {}} empty={null}>
          {(items) => <List aria-label="Saved projects">{items.map((item) => <ListRow key={item} title={item} />)}</List>}
        </AsyncView>
      </Stack>
    </section>
  );
}
