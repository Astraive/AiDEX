import { useState } from "react";
import {
  Button,
  Card,
  Checkbox,
  CheckboxGroup,
  ChoiceCardGroup,
  Collapsible,
  CollapsiblePanel,
  CollapsibleTrigger,
  Grid,
  Heading,
  IconButton,
  Kbd,
  PasswordField,
  ScrollArea,
  SearchField,
  SegmentedControl,
  Select,
  Stack,
  SwatchPicker,
  Switch,
  TabPanel,
  Tabs,
  Text,
  TextArea,
  TextField,
  type ButtonVariant,
  type IconButtonVariant,
} from "../../src/primitives";
import { Button as BaseButton } from "../../src/components/ui/button";
import { ArrowRightIcon, FolderIcon, LockIcon, PlusIcon, SearchIcon, TrashIcon, XIcon } from "../../src/icons";

const BUTTONS: readonly ButtonVariant[] = ["primary", "tonal", "raised", "outline", "ghost", "danger"];
const ICON_BUTTONS: readonly IconButtonVariant[] = ["ghost", "soft", "solid", "primary"];
const SIZES = ["sm", "md", "lg", "xl"] as const;
const LONG = "A label that is far too long for the space it gets and has to end in an ellipsis";

const TABS = ["Overview", "Files", "Changes", "Terminal", "Checkpoints", "Permissions", "History"].map((label) => ({
  value: label.toLowerCase(),
  label,
  count: label === "Changes" ? 12 : undefined,
  disabled: label === "Terminal",
}));

/** Rows too narrow for what they hold: the field gives way first, but never collapses. */
function NarrowRows() {
  const [filter, setFilter] = useState("all");
  return (
    <Stack gap={3} role="group" aria-label="Narrow rows" style={{ width: 420 }}>
      <Stack direction="row" gap={3} align="center">
        <SearchField label="Search models" placeholder="Search" />
        <SegmentedControl
          label="Shown models"
          options={[
            { value: "all", label: "All" },
            { value: "installed", label: "Installed" },
            { value: "available", label: "Available" },
          ]}
          value={filter}
          onValueChange={setFilter}
        />
        <Button>Refresh</Button>
      </Stack>
      <Stack direction="row" gap={3} align="center">
        <TextField label="Folder" />
        <Text>New projects go in this folder, unless you choose another one when you create them.</Text>
      </Stack>
      <Stack direction="row" gap={3} align="end">
        <TextField label="Server" />
        <Button>Test the server</Button>
      </Stack>
      <Stack style={{ width: 64 }}>
        <TextField label="Port" />
      </Stack>
    </Stack>
  );
}

/** Buttons whose action fails, now or later, in the wrappers and as the chat uses them. */
function Failing() {
  const fail = (event: { currentTarget: Element }) => {
    throw new Error(event.currentTarget.textContent || "Fail icon");
  };
  return (
    <Stack direction="row" gap={2} align="center" wrap>
      <Button onClick={fail}>Fail</Button>
      <IconButton label="Fail icon" icon={<XIcon />} onClick={fail} />
      <BaseButton onClick={fail}>Fail base</BaseButton>
      <Button onClick={async (event) => fail(event)}>Fail later</Button>
      <BaseButton onClick={async (event) => fail(event)}>Fail base later</BaseButton>
    </Stack>
  );
}

/** Every control in its variants, sizes and states. The keyboard tests drive this section too. */
export function Controls() {
  const [on, setOn] = useState(false);
  const [target, setTarget] = useState("portable");
  const [place, setPlace] = useState("drive");
  const [extras, setExtras] = useState<string[]>(["editor"]);
  const [section, setSection] = useState("overview");
  const [view, setView] = useState("files");
  const [range, setRange] = useState("week");
  const [color, setColor] = useState("#10c77e");
  const [secret, setSecret] = useState("");
  const [presses, setPresses] = useState(0);
  const [reports, setReports] = useState("not asked");
  // A promise that never settles: the button stays ready for the next press.
  const press = () => {
    setPresses((count) => count + 1);
    return new Promise<void>(() => {});
  };
  return (
    <Stack gap={5}>
      <Heading level={1}>Controls</Heading>
      <Stack direction="row" gap={2} align="center" wrap>
        {BUTTONS.map((variant) => (
          <Button key={variant} variant={variant} icon={variant === "danger" ? <TrashIcon /> : <PlusIcon />}>
            {`Button ${variant}`}
          </Button>
        ))}
        <Button disabled>Off</Button>
        <Button disabled focusableWhenDisabled onClick={press}>
          Waiting
        </Button>
        <Button onClick={press}>{`Pressed ${presses}`}</Button>
      </Stack>
      <Failing />
      <Stack direction="row" gap={2} align="center" wrap>
        {SIZES.map((size) => (
          <Button key={size} size={size} trailing={<ArrowRightIcon />}>
            {`Size ${size}`}
          </Button>
        ))}
        <Button shape="pill" variant="primary">
          Pill
        </Button>
        {SIZES.map((size) => (
          <IconButton key={size} size={size} label={`Search ${size}`} icon={<SearchIcon />} />
        ))}
        {ICON_BUTTONS.map((variant) => (
          <IconButton key={variant} variant={variant} label={`Icon ${variant}`} icon={<FolderIcon />} />
        ))}
        <IconButton shape="circle" selected label="Selected" icon={<FolderIcon />} />
        <IconButton disabled label="Unavailable" icon={<XIcon />} />
        <IconButton label="Delete" title="Deletes the project" shortcut="Del" icon={<TrashIcon />} />
      </Stack>
      <Grid columns={3} gap={4}>
        <Stack gap={3}>
          <Button fullWidth align="center" variant="primary" size="lg" trailing={<ArrowRightIcon />}>
            Continue
          </Button>
          <Button fullWidth variant="ghost" icon={<FolderIcon />} trailing={<Kbd>Ctrl O</Kbd>}>
            {LONG}
          </Button>
          <SegmentedControl
            label="Range"
            options={[
              { value: "day", label: "Day" },
              { value: "week", label: "Week" },
              { value: "month", label: "Month" },
            ]}
            value={range}
            onValueChange={setRange}
          />
          <SegmentedControl
            size="sm"
            disabled
            label="Locked range"
            options={[
              { value: "day", label: "Day" },
              { value: "week", label: "Week" },
            ]}
            value="day"
            onValueChange={() => {}}
          />
          <Stack direction="row" gap={2} align="center">
            <Switch label="Follow" checked={on} onCheckedChange={setOn} />
            <Switch label="Always on" checked disabled onCheckedChange={() => {}} />
            <SwatchPicker
              label="Label color"
              allowCustom
              swatches={[
                { value: "#10c77e", label: "Mint" },
                { value: "#e0a33a", label: "Amber" },
              ]}
              value={color}
              onValueChange={setColor}
            />
          </Stack>
        </Stack>
        <Stack gap={3}>
          <TextField label="Project name" hint="Shown in the sidebar." placeholder="Website" />
          <TextField label="Address" error="Enter a full address." defaultValue="exam" />
          <TextField label="Locked name" disabled defaultValue="Notes" />
          <TextField
            label="Filter"
            labelVisibility="hidden"
            shape="pill"
            size="lg"
            placeholder="Filter files"
            leadingIcon={<SearchIcon />}
            trailing={<IconButton size="sm" label="Clear filter" icon={<XIcon />} />}
          />
        </Stack>
        <form aria-label="Sign in" onSubmit={(event) => event.preventDefault()}>
          <Stack gap={3}>
            <PasswordField
              label="Passphrase"
              name="passphrase"
              leadingIcon={<LockIcon />}
              value={secret}
              onChange={(event) => setSecret(event.target.value)}
            />
            <TextArea label="Prompt" rows={3} defaultValue="Read the notes and write a summary." />
            <TextArea label="Configuration" rows={2} monospace error="Line 2 is not valid." defaultValue={"port = 3311\nhost ="} />
            <Select
              label="Runtime version"
              name="runtime"
              hint="Used for new tasks."
              options={[
                { value: "stable", label: "Stable" },
                { value: "beta", label: "Beta" },
                { value: "nightly", label: "Nightly", disabled: true },
              ]}
            />
            <Checkbox
              label="Send reports"
              description={`Once a week: ${reports}.`}
              name="reports"
              value="weekly"
              onChange={(event) => setReports(event.target.checked ? "on" : "off")}
            />
            <Button type="submit">Sign in</Button>
          </Stack>
        </form>
      </Grid>
      <Grid columns={2} gap={4}>
        <ChoiceCardGroup
          label="Install location"
          columns={2}
          options={[
            { value: "portable", title: "Portable", description: "Everything stays on one drive.", icon: <FolderIcon />, meta: "4.2 GB" },
            { value: "local", title: "This computer", description: "Settings stay in your home folder.", icon: <FolderIcon /> },
          ]}
          value={target}
          onValueChange={setTarget}
        />
        <ChoiceCardGroup
          label="Backup"
          variant="rows"
          options={[
            { value: "drive", title: "On the drive", description: "Next to your projects.", meta: "Recommended" },
            { value: "none", title: "No backup" },
            { value: "cloud", title: "In the cloud", description: "Not available yet.", disabled: true },
          ]}
          value={place}
          onValueChange={setPlace}
        />
        <CheckboxGroup
          label="Extras"
          options={[
            { value: "editor", title: "Editor", description: "Edit files next to the chat.", meta: "120 MB" },
            { value: "samples", title: "Sample projects", meta: "8 MB" },
            { value: "voice", title: "Voice", description: "Not available yet.", disabled: true },
          ]}
          value={extras}
          onValueChange={setExtras}
        />
        <Stack gap={3}>
          <Tabs id="sections" label="Project sections" variant="underline" items={TABS} value={section} onValueChange={setSection} />
          <TabPanel tabsId="sections" value={section}>
            <Text>{`Showing ${section}.`}</Text>
          </TabPanel>
          <Tabs
            id="views"
            label="Project views"
            items={[
              { value: "files", label: "Files", icon: <FolderIcon /> },
              { value: "search", label: "Search", icon: <SearchIcon /> },
            ]}
            value={view}
            onValueChange={setView}
          />
          <TabPanel tabsId="views" value={view}>
            <Text>{`Showing ${view}.`}</Text>
          </TabPanel>
          <Collapsible>
            <CollapsibleTrigger render={<Button variant="ghost" />}>Raw request</CollapsibleTrigger>
            <CollapsiblePanel>
              <Text tone="muted">The request as it was sent.</Text>
            </CollapsiblePanel>
          </Collapsible>
          <Card>
            <Stack style={{ height: 120 }}>
              <ScrollArea aria-label="Log">
                {Array.from({ length: 20 }, (_, index) => (
                  <Text key={index} tone="muted">{`Line ${index + 1}`}</Text>
                ))}
              </ScrollArea>
            </Stack>
          </Card>
        </Stack>
      </Grid>
      <NarrowRows />
    </Stack>
  );
}
