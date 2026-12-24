import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { ImageLightbox } from "../../src/components/attachments";
import { Composer } from "../../src/components/composer";
import { ModelPicker, ModelPickerTrigger, type ModelPickerModel, type ModelPickerProvider } from "../../src/components/ModelPicker";
import {
  AlertDialog,
  CommandMenu,
  commandMenuFieldProps,
  CommandPalette,
  Dialog,
  ToastProvider,
  ToastRegion,
  useToastManager,
  type CommandMenuItem,
  type CommandMenuSection,
  type ToastMessage,
} from "../../src/components/overlay";
import { AppShell } from "../../src/desktop";
import { CopyIcon, FolderIcon, LockIcon, PlusIcon, SettingsIcon, TrashIcon } from "../../src/icons";
import {
  Button,
  Card,
  Grid,
  hasModalLayer,
  Heading,
  IconButton,
  layerCount,
  Menu,
  MenuCheckboxItem,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuPopup,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuSub,
  MenuSubPopup,
  MenuSubTrigger,
  MenuTrigger,
  Popover,
  Select,
  Stack,
  Text,
  TextArea,
  TextField,
  Tooltip,
} from "../../src/primitives";

const MODELS = [
  { value: "small", label: "Small" },
  { value: "medium", label: "Medium" },
  { value: "large", label: "Large", disabled: true },
  { value: "local", label: "Local, runs on this computer" },
];
const COUNTRIES = Array.from({ length: 40 }, (_, index) => ({ value: String(index), label: `Choice ${index + 1}` }));

const PROVIDERS: readonly ModelPickerProvider[] = [
  { id: "cloud", name: "Example Cloud", brand: "example", status: "ready" },
  { id: "drive", name: "Local models", brand: "local", status: "ready", kind: "local" },
];
const PICKABLE: readonly ModelPickerModel[] = [
  { key: "cloud/swift", providerId: "cloud", name: "Swift" },
  { key: "cloud/steady", providerId: "cloud", name: "Steady" },
  { key: "drive/pocket", providerId: "drive", name: "Pocket" },
];

const COMMANDS: readonly CommandMenuItem[] = [
  { id: "export", title: "Export conversation", description: "Not available while a reply is running", disabled: true, badge: "Chat" },
  { id: "rename", title: "Rename conversation", icon: <FolderIcon />, badge: "Chat" },
  { id: "open", title: "Open settings", description: "Appearance, shortcuts and updates", icon: <SettingsIcon /> },
];
const PIXEL =
  "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI0MDAiIGhlaWdodD0iMjQwIj48cmVjdCB3aWR0aD0iNDAwIiBoZWlnaHQ9IjI0MCIgZmlsbD0iIzEwYzc3ZSIvPjwvc3ZnPg==";

/** The commands whose title holds `query`, best first, in two groups. */
function find(query: string): CommandMenuSection[] {
  const needle = query.trim().toLowerCase();
  const found = COMMANDS.filter(({ title }) => title.toLowerCase().includes(needle));
  return [
    { id: "chat", label: "Conversation", items: found.filter(({ badge }) => badge) },
    { id: "app", label: "AiDEX", items: found.filter(({ badge }) => !badge) },
  ];
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <Card padding="md">
      <Stack gap={3}>
        <Heading level={2}>
          {title}
        </Heading>
        {children}
      </Stack>
    </Card>
  );
}

/** What a page shortcut asks before it acts, written down when F2 is pressed. */
function Layers() {
  const [seen, setSeen] = useState("not asked");
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "F2") setSeen(`${layerCount()} open, ${hasModalLayer() ? "page behind a dialog" : "page free"}`);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
  return <Text tone="muted">Layers: {seen}</Text>;
}

function Menus() {
  const [last, setLast] = useState("nothing");
  const [wrap, setWrap] = useState(true);
  const [sort, setSort] = useState("name");
  return (
    <Section title="Menu and select">
      <Stack direction="row" gap={3} align="center">
        <Menu>
          <MenuTrigger render={<Button>Actions</Button>} />
          <MenuPopup>
            <MenuItem icon={<PlusIcon />} shortcut="Ctrl N" onClick={() => setLast("new file")}>
              New file
            </MenuItem>
            <Tooltip content="Choose a folder first." side="right">
              <MenuItem icon={<CopyIcon />} disabled onClick={() => setLast("duplicate")}>
                Duplicate
              </MenuItem>
            </Tooltip>
            <MenuSub>
              <MenuSubTrigger icon={<FolderIcon />}>Move to</MenuSubTrigger>
              <MenuSubPopup>
                <MenuItem onClick={() => setLast("archive")}>Archive</MenuItem>
                <MenuItem onClick={() => setLast("drafts")}>Drafts</MenuItem>
              </MenuSubPopup>
            </MenuSub>
            <MenuSeparator />
            <MenuCheckboxItem checked={wrap} onCheckedChange={setWrap}>
              Wrap lines
            </MenuCheckboxItem>
            <MenuGroup>
              <MenuGroupLabel>Sort by</MenuGroupLabel>
              <MenuRadioGroup value={sort} onValueChange={setSort}>
                <MenuRadioItem value="name">Name</MenuRadioItem>
                <MenuRadioItem value="date">Date</MenuRadioItem>
              </MenuRadioGroup>
            </MenuGroup>
            <MenuSeparator />
            <MenuItem icon={<TrashIcon />} tone="danger" onClick={() => setLast("delete")}>
              Delete
            </MenuItem>
          </MenuPopup>
        </Menu>
        <Button onClick={() => setLast("beside the menu")}>Beside the menu</Button>
      </Stack>
      <Text tone="muted">
        Last: {last}, wrap {wrap ? "on" : "off"}, by {sort}
      </Text>
      <Selects />
    </Section>
  );
}

function Selects() {
  const [model, setModel] = useState("small");
  const [sent, setSent] = useState("");
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setSent(new URLSearchParams(new FormData(event.currentTarget) as unknown as Record<string, string>).toString());
  };
  return (
    <form onSubmit={submit}>
      <Stack gap={3}>
        <Select label="Model" name="model" hint="Used for new chats." options={MODELS} value={model} onValueChange={setModel} />
        <Stack direction="row" gap={3} align="center">
          <Select label="Choice" name="choice" variant="ghost" labelVisibility="hidden" options={COUNTRIES} defaultValue="30" />
          <Select label="Locked" labelVisibility="hidden" options={MODELS} disabled />
          <Button type="submit">Send</Button>
        </Stack>
        <Text tone="muted">
          Sent: {sent || "nothing"}
        </Text>
      </Stack>
    </form>
  );
}

function Details() {
  const [open, setOpen] = useState(false);
  const [more, setMore] = useState(false);
  const anchorRef = useRef<HTMLButtonElement>(null);
  const moreRef = useRef<HTMLButtonElement>(null);
  return (
    <Section title="Popover">
      <Stack direction="row" gap={3} align="center">
        <Button ref={anchorRef} aria-expanded={open} onClick={() => setOpen(!open)}>
          Details
        </Button>
        <Popover open={open} onOpenChange={setOpen} anchorRef={anchorRef} label="Details of the file">
          <Card padding="md">
            <Stack gap={3}>
              <TextField label="File name" defaultValue="notes.md" />
              <Select label="Format" options={MODELS} />
              <Button ref={moreRef} aria-expanded={more} onClick={() => setMore(!more)}>
                More
              </Button>
              <Popover open={more} onOpenChange={setMore} anchorRef={moreRef} placement="bottom-end" label="More about the file">
                <Card padding="md">
                  <Button>Show in folder</Button>
                </Card>
              </Popover>
            </Stack>
          </Card>
        </Popover>
        <Button>After details</Button>
      </Stack>
      <Layers />
      <InScroller />
    </Section>
  );
}

/** The model picker of a message form: nothing pressed in the picker may send the draft. */
function Composing() {
  const [draft, setDraft] = useState("");
  const [sent, setSent] = useState("nothing");
  const [open, setOpen] = useState(false);
  const [value, setValue] = useState("cloud/swift");
  const anchorRef = useRef<HTMLButtonElement>(null);
  const model = PICKABLE.find(({ key }) => key === value);
  // Opens it with focus still in the draft, as the app's shortcut does.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "F4") setOpen(true);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
  return (
    <Section title="Message form">
      <Composer
        label="Prompt"
        submitLabel="Ask"
        value={draft}
        onValueChange={setDraft}
        onSubmit={(text) => {
          setSent(text);
          setDraft("");
        }}
        toolbarEnd={
          <>
            <ModelPickerTrigger
              ref={anchorRef}
              provider={PROVIDERS.find(({ id }) => id === model?.providerId)}
              model={model}
              open={open}
              onToggle={() => setOpen(!open)}
            />
            <ModelPicker
              open={open}
              onOpenChange={setOpen}
              anchorRef={anchorRef}
              providers={PROVIDERS}
              models={PICKABLE}
              value={value}
              onValueChange={setValue}
              favorites={new Set()}
              onToggleFavorite={() => {}}
            />
          </>
        }
      />
      <Text tone="muted">
        Asked: {sent}
      </Text>
    </Section>
  );
}

/**
 * Controls that are all off while a choice is saved, under a reply that names its source: focus
 * waits for the control that was used and never goes to the source instead. A `saved` event ends the
 * saving, and a `save` event starts it from outside, as a timer or another window would.
 */
function Saving() {
  const [saving, setSaving] = useState(false);
  const [followed, setFollowed] = useState(0);
  const [open, setOpen] = useState<"model" | "rename" | "ask" | null>(null);
  const [folders, setFolders] = useState(false);
  const [value, setValue] = useState("cloud/swift");
  const anchorRef = useRef<HTMLButtonElement>(null);
  const foldersRef = useRef<HTMLButtonElement>(null);
  const model = PICKABLE.find(({ key }) => key === value);
  const save = () => {
    setSaving(true);
    setOpen(null);
  };
  useEffect(() => {
    const onSaved = () => setSaving(false);
    window.addEventListener("saved", onSaved);
    window.addEventListener("save", save);
    return () => {
      window.removeEventListener("saved", onSaved);
      window.removeEventListener("save", save);
    };
  }, []);
  return (
    <Section title="Saved choices">
      <Stack direction="row">
        <Button onClick={() => setFollowed(followed + 1)}>Source of the reply</Button>
      </Stack>
      <Stack direction="row" gap={3} align="center" wrap>
        <ModelPickerTrigger
          ref={anchorRef}
          provider={PROVIDERS.find(({ id }) => id === model?.providerId)}
          model={model}
          open={open === "model"}
          onToggle={() => setOpen(open === "model" ? null : "model")}
          disabled={saving}
        />
        <ModelPicker
          open={open === "model"}
          onOpenChange={(next) => setOpen(next ? "model" : null)}
          anchorRef={anchorRef}
          providers={PROVIDERS}
          models={PICKABLE}
          value={value}
          onValueChange={(next) => {
            setValue(next);
            save();
          }}
          favorites={new Set()}
          onToggleFavorite={() => {}}
        />
        <Menu>
          <MenuTrigger render={<Button disabled={saving}>Saved actions</Button>} />
          <MenuPopup>
            <MenuItem onClick={save}>Save now</MenuItem>
            <MenuItem onClick={() => setOpen("rename")}>Rename from menu</MenuItem>
          </MenuPopup>
        </Menu>
        <Button disabled={saving} onClick={() => setOpen("rename")}>
          Rename saved
        </Button>
        <Button disabled={saving} onClick={() => setOpen("ask")}>
          Reset saved
        </Button>
      </Stack>
      <Dialog open={open === "rename"} title="Rename the saved file" onClose={() => setOpen(null)}>
        <form
          onSubmit={(event) => {
            event.preventDefault();
            save();
          }}
        >
          <TextField label="Saved name" />
        </form>
        <Stack direction="row">
          <Button ref={foldersRef} aria-expanded={folders} disabled={saving} onClick={() => setFolders(!folders)}>
            Saved folder
          </Button>
        </Stack>
        <Popover open={folders} onOpenChange={setFolders} anchorRef={foldersRef} label="Folders">
          <Button
            onClick={() => {
              setSaving(true);
              setFolders(false);
            }}
          >
            Drafts folder
          </Button>
          <Button
            onClick={() => {
              setFolders(false);
              save();
            }}
          >
            Drafts folder and close
          </Button>
        </Popover>
      </Dialog>
      <AlertDialog
        open={open === "ask"}
        title="Reset the saved file?"
        description="Its choices go back to the start."
        confirmLabel="Reset"
        onConfirm={save}
        onClose={() => setOpen(null)}
      />
      <Text tone="muted">
        Followed: {followed}, {saving ? "saving" : "saved"}
      </Text>
    </Section>
  );
}

const PAGES: readonly CommandMenuItem[] = [{ id: "page", title: "Next page" }];

/** Picks that open another page, which takes focus as it shows, as the app's pages do with their title. */
function Leaving() {
  const [open, setOpen] = useState<"dialog" | "question" | "palette" | "popover" | "both" | null>(null);
  const [visits, setVisits] = useState(0);
  const [presses, setPresses] = useState(0);
  const pageRef = useRef<HTMLButtonElement>(null);
  const anchorRef = useRef<HTMLButtonElement>(null);
  const innerRef = useRef<HTMLButtonElement>(null);
  const [inner, setInner] = useState(false);
  const leave = () => {
    setOpen(null);
    setInner(false);
    setVisits(visits + 1);
  };
  const next = <Button onClick={leave}>Next page</Button>;
  useEffect(() => {
    if (visits > 0) pageRef.current?.focus();
  }, [visits]);
  // The owner ends what is open by itself, e.g. once its work is done.
  useEffect(() => {
    const onDone = () => setOpen(null);
    window.addEventListener("done", onDone);
    return () => window.removeEventListener("done", onDone);
  }, []);
  return (
    <Section title="Other pages">
      <Stack direction="row" gap={3} align="center" wrap>
        <Button onClick={() => setOpen("dialog")}>Leave from a dialog</Button>
        <Button onClick={() => setOpen("question")}>Leave from a question</Button>
        <Button onClick={() => setOpen("palette")}>Leave from a palette</Button>
        <Button onClick={() => setOpen("both")}>Leave from both</Button>
        <Button ref={anchorRef} aria-expanded={open === "popover"} onClick={() => setOpen(open === "popover" ? null : "popover")}>
          Leave from a popover
        </Button>
        <Popover open={open === "popover"} onOpenChange={(shown) => setOpen(shown ? "popover" : null)} anchorRef={anchorRef} label="Pages">
          {next}
        </Popover>
        <Menu>
          <MenuTrigger render={<Button>Leave from a menu</Button>} />
          <MenuPopup>
            <MenuItem onClick={leave}>Next page</MenuItem>
          </MenuPopup>
        </Menu>
        <Select label="Leave from a list" options={[{ value: "this", label: "This page" }, { value: "next", label: "Next page" }]} value="this" onValueChange={leave} />
      </Stack>
      <Dialog open={open === "dialog"} title="Leave this page" onClose={() => setOpen(null)}>
        {next}
      </Dialog>
      <Dialog open={open === "both"} title="Leave from inside" onClose={() => setOpen(null)}>
        <Stack direction="row">
          <Button ref={innerRef} aria-expanded={inner} onClick={() => setInner(!inner)}>
            Choose a page
          </Button>
        </Stack>
        <Popover open={inner} onOpenChange={setInner} anchorRef={innerRef} label="Pages">
          {next}
        </Popover>
      </Dialog>
      <AlertDialog
        open={open === "question"}
        title="Leave this page?"
        description="Nothing is lost."
        confirmLabel="Next page"
        onConfirm={leave}
        onClose={() => setOpen(null)}
      />
      <CommandPalette
        open={open === "palette"}
        onClose={() => setOpen(null)}
        label="Pages"
        query=""
        onQueryChange={() => {}}
        sections={[{ id: "pages", items: PAGES }]}
        onSelect={leave}
      />
      <Stack direction="row">
        <Button ref={pageRef} onClick={() => setPresses(presses + 1)}>
          {`Page ${visits}, pressed ${presses}`}
        </Button>
      </Stack>
    </Section>
  );
}

/** A popover whose button scrolls away under it. */
function InScroller() {
  const [open, setOpen] = useState(false);
  const anchorRef = useRef<HTMLButtonElement>(null);
  return (
    <div role="region" aria-label="Scrolled files" tabIndex={0} style={{ height: 96, overflow: "auto" }}>
      <div style={{ height: 400, paddingTop: 48 }}>
        <Button ref={anchorRef} aria-expanded={open} onClick={() => setOpen(!open)}>
          Row actions
        </Button>
        <Popover open={open} onOpenChange={setOpen} anchorRef={anchorRef} label="Actions for the row" role="group">
          <Button>Rename row</Button>
        </Popover>
      </div>
    </div>
  );
}

function Dialogs() {
  const [open, setOpen] = useState<"edit" | "text" | "locked" | "wide" | null>(null);
  const [name, setName] = useState("Notes");
  const [asking, setAsking] = useState(false);
  const close = () => setOpen(null);
  return (
    <Section title="Dialog">
      <Stack direction="row" gap={3} align="center" wrap>
        <Button onClick={() => setOpen("edit")}>Edit project</Button>
        <Button onClick={() => setOpen("text")}>Read terms</Button>
        <Button onClick={() => setOpen("locked")}>Set up</Button>
        <Button onClick={() => setOpen("wide")}>Compare</Button>
        <Guarded />
        <Menu>
          <MenuTrigger render={<IconButton label="Project menu" icon={<SettingsIcon />} />} />
          <MenuPopup>
            <MenuItem onClick={() => setOpen("edit")}>Edit from menu</MenuItem>
          </MenuPopup>
        </Menu>
      </Stack>
      <Dialog
        open={open === "edit"}
        title={`Edit ${name}`}
        description="Changes apply to new chats."
        onClose={close}
        footer={
          <>
            <Button onClick={close}>Cancel</Button>
            <Button variant="primary" onClick={close}>
              Save
            </Button>
          </>
        }
      >
        <TextField label="Project name" value={name} onChange={(event) => setName(event.target.value)} />
        <Select label="Project model" options={MODELS} />
        <Stack direction="row" gap={3} align="center">
          <IconButton label="Lock project" icon={<LockIcon />} />
          <Menu>
            <MenuTrigger render={<Button>Project actions</Button>} />
            <MenuPopup>
              <MenuItem tone="danger" onClick={() => setAsking(true)}>
                Delete project
              </MenuItem>
            </MenuPopup>
          </Menu>
          <NotifyButton />
        </Stack>
        <AlertDialog
          open={asking}
          title="Delete this project?"
          description="Its chats are deleted. Files on the drive are kept."
          confirmLabel="Delete project"
          onConfirm={() => {
            setAsking(false);
            close();
          }}
          onClose={() => setAsking(false)}
        />
      </Dialog>
      <Dialog open={open === "text"} title="Terms" onClose={close}>
        {Array.from({ length: 30 }, (_, index) => (
          <Text key={index}>Paragraph {index + 1}. Nothing in this text can take focus, so the keyboard scrolls it.</Text>
        ))}
      </Dialog>
      <Dialog open={open === "locked"} title="Set up the drive" onClose={close} dismissible={false}>
        <Text>Only the Close button ends this.</Text>
      </Dialog>
      <Dialog open={open === "wide"} title="Compare" size="xl" onClose={close}>
        <FocusesItself />
      </Dialog>
    </Section>
  );
}

/** Closing asks first, in a dialog beside this one rather than inside it; Discard then closes both. */
function Guarded() {
  const [open, setOpen] = useState(false);
  const [asking, setAsking] = useState(false);
  return (
    <>
      <Button onClick={() => setOpen(true)}>Write note</Button>
      <Dialog open={open} title="New note" onClose={() => setAsking(true)}>
        <TextField label="Note" />
      </Dialog>
      <AlertDialog
        open={asking}
        title="Discard the note?"
        description="It was not saved."
        confirmLabel="Discard"
        cancelLabel="Keep writing"
        onConfirm={() => {
          setAsking(false);
          setOpen(false);
        }}
        onClose={() => setAsking(false)}
      />
    </>
  );
}

/** A field that content focuses in its own effect, as an editor does, and a popover inside the dialog. */
function FocusesItself() {
  const ref = useRef<HTMLInputElement>(null);
  const [open, setOpen] = useState(false);
  const anchorRef = useRef<HTMLButtonElement>(null);
  useEffect(() => ref.current?.focus(), []);
  return (
    <>
      <TextField label="First" />
      <TextField ref={ref} label="Second" />
      <Stack direction="row">
        <Button ref={anchorRef} aria-expanded={open} onClick={() => setOpen(!open)}>
          Filter
        </Button>
      </Stack>
      <Popover open={open} onOpenChange={setOpen} anchorRef={anchorRef} label="Filter the comparison">
        <Card padding="md">
          <TextField label="Contains" />
        </Card>
      </Popover>
    </>
  );
}

/** Deleting a row: the row that takes its place gets focus. The first try fails, to show the message. */
function Deleting() {
  const [rows, setRows] = useState(["Alpha", "Beta", "Gamma"]);
  const [asked, setAsked] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const nextRef = useRef<string | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const remove = () => {
    if (!error) {
      setBusy(true);
      setTimeout(() => {
        setBusy(false);
        setError("The drive did not answer. Try again.");
      }, 300);
      return;
    }
    const index = rows.indexOf(asked!);
    nextRef.current = rows[index + 1] ?? rows[index - 1] ?? null;
    setRows(rows.filter((row) => row !== asked));
    setAsked(null);
  };
  return (
    <Section title="Alert dialog">
      <Stack direction="row" gap={3} align="center" ref={listRef}>
        {rows.map((row) => (
          <Button
            key={row}
            data-row={row}
            variant="danger"
            icon={<TrashIcon />}
            onClick={() => {
              setError(undefined);
              setAsked(row);
            }}
          >
            Delete {row}
          </Button>
        ))}
      </Stack>
      <AlertDialog
        open={asked !== null}
        title={`Delete ${asked}?`}
        description="This cannot be undone."
        confirmLabel="Delete"
        busy={busy}
        error={error}
        onConfirm={remove}
        onClose={() => setAsked(null)}
        returnFocus={() => listRef.current?.querySelector<HTMLElement>(`[data-row="${nextRef.current}"]`)}
      />
    </Section>
  );
}

function Searching() {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [ran, setRan] = useState("nothing");
  const [draft, setDraft] = useState("");
  const [activeId, setActiveId] = useState<string | null>(null);
  const [closed, setClosed] = useState(false);
  const fieldRef = useRef<HTMLTextAreaElement>(null);
  const anchorRef = useRef<HTMLDivElement>(null);
  const suggesting = draft.startsWith("/") && !closed;
  return (
    <Section title="Command palette and menu">
      <Button onClick={() => setOpen(true)}>Search commands</Button>
      <CommandPalette
        open={open}
        onClose={() => {
          setOpen(false);
          setQuery("");
        }}
        label="Commands"
        placeholder="Type a command"
        query={query}
        onQueryChange={setQuery}
        sections={find(query)}
        onSelect={(item) => {
          setRan(item.title);
          setOpen(false);
        }}
      />
      <div ref={anchorRef}>
        <TextArea
          ref={fieldRef}
          label="Message"
          rows={2}
          placeholder="Type / for commands"
          value={draft}
          onChange={(event) => {
            setDraft(event.target.value);
            setClosed(false);
          }}
          {...commandMenuFieldProps({ listId: "suggestions", open: suggesting, activeId })}
        />
      </div>
      <CommandMenu
        open={suggesting}
        anchorRef={anchorRef}
        inputRef={fieldRef}
        query={draft}
        sections={find(draft.slice(1))}
        activeId={activeId}
        onActiveChange={setActiveId}
        onSelect={(item) => {
          setRan(item.title);
          setDraft("");
        }}
        onClose={() => setClosed(true)}
        id="suggestions"
        label="Suggestions"
      />
      <Text tone="muted">
        Ran: {ran}
      </Text>
    </Section>
  );
}

function NotifyButton() {
  const { notify } = useToastManager();
  return <Button onClick={() => notify("Saved to the drive.", "success")}>Notify</Button>;
}

function Notifying() {
  const { notify } = useToastManager();
  const [kept, setKept] = useState<ToastMessage[]>([]);
  const [viewing, setViewing] = useState(false);
  return (
    <Section title="Notifications and images">
      <Stack direction="row" gap={3} align="center" wrap>
        <NotifyButton />
        <Button onClick={() => notify("The drive is full. Free some space and try again, or choose another drive.", "danger")}>
          Notify a problem
        </Button>
        <Button onClick={() => notify("An update is ready.")}>Notify an update</Button>
        <Button onClick={() => setKept([{ id: "kept", message: "Kept by its owner." }])}>Keep a message</Button>
        <Button onClick={() => setViewing(true)}>View image</Button>
      </Stack>
      <Text tone="muted">
        Kept: {kept.length}
      </Text>
      <ToastRegion toasts={kept} onDismiss={(id) => setKept((toasts) => toasts.filter((toast) => toast.id !== id))} />
      <ImageLightbox
        open={viewing}
        images={[{ name: "Green", src: PIXEL }]}
        index={0}
        onIndexChange={() => {}}
        onClose={() => setViewing(false)}
      />
    </Section>
  );
}

/** Every surface that opens over the page, alone and inside another. The keyboard tests drive this page. */
export function Overlays() {
  return (
    <ToastProvider>
      <Heading level={1} size="title">
        Overlays
      </Heading>
      <Grid columns={2} gap={4}>
        <Menus />
        <Details />
        <Dialogs />
        <Deleting />
        <Searching />
        <Composing />
        <Notifying />
        <Saving />
        <Leaving />
      </Grid>
    </ToastProvider>
  );
}

/** The desktop frame in a narrow window, with a menu and a dialog opened from its floating sidebar. */
export function Shell() {
  const [open, setOpen] = useState(false);
  const [asking, setAsking] = useState(false);
  const toggleRef = useRef<HTMLButtonElement>(null);
  return (
    <div style={{ position: "relative", height: 480 }}>
      <AppShell
        rail={<nav aria-label="Main" />}
        sidebarMode="overlay"
        sidebarOpen={open}
        onSidebarOpenChange={setOpen}
        sidebarToggleRef={toggleRef}
        sidebar={
          <Stack gap={3}>
            <Menu>
              <MenuTrigger render={<Button>Sidebar menu</Button>} />
              <MenuPopup>
                <MenuItem onClick={() => setAsking(true)}>Rename</MenuItem>
              </MenuPopup>
            </Menu>
            <Dialog open={asking} title="Rename" onClose={() => setAsking(false)}>
              <TextField label="New name" />
            </Dialog>
          </Stack>
        }
      >
        <Button ref={toggleRef} onClick={() => setOpen(true)}>
          Show sidebar
        </Button>
        <Layers />
      </AppShell>
    </div>
  );
}
