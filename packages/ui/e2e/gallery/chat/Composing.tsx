import { useRef, useState } from "react";
import { MessageAttachments } from "../../../src/components/attachments/MessageAttachments";
import { AttachmentTray, type AttachmentTrayItem } from "../../../src/components/attachments/AttachmentTray";
import { Composer } from "../../../src/components/composer/Composer";
import { useTriggerMenu, type TriggerMenuSource } from "../../../src/components/composer/useTriggerMenu";
import { ModelPicker, ModelPickerTrigger, type ModelPickerModel, type ModelPickerProvider } from "../../../src/components/ModelPicker";
import { ChatIcon, ClipboardCheckIcon, FileIcon, GlobeIcon, SparklesIcon, StopIcon } from "../../../src/icons";
import { IconButton, Stack, Text } from "../../../src/primitives";
import { Section } from "./Section";

const nothing = () => {};

const PICTURE = `data:image/svg+xml,${encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" width="80" height="60"><rect width="80" height="60" fill="#2b6cb0"/><circle cx="56" cy="20" r="9" fill="#f6e05e"/><path d="M0 60l28-32 18 20 12-12 22 24z" fill="#276749"/></svg>',
)}`;

const ATTACHMENTS: AttachmentTrayItem[] = [
  { id: "1", name: "sketch.svg", kind: "image", size: 412, previewUrl: PICTURE, status: "ready" },
  { id: "2", name: "a report with a name that is longer than its card.pdf", kind: "pdf", size: 3_400_000, status: "uploading", progress: 0.42 },
  { id: "3", name: "limits.csv", kind: "text", size: 48_000, status: "failed", error: "The file is larger than 32 KB" },
  { id: "4", name: "notes.md", kind: "text", size: 2_100, status: "pending" },
];

const COMMANDS = [
  { id: "plan", title: "plan", description: "Agree on the steps first", icon: <ClipboardCheckIcon /> },
  { id: "web", title: "web", description: "No web search is set up", icon: <GlobeIcon />, disabled: true },
  { id: "chat", title: "chat", description: "Talk without tools", icon: <ChatIcon /> },
];
const FILES = ["README.md", "src/limit.ts", "src/list.ts", "src/queue.ts"];
const SKILLS = [
  { name: "review", description: "Check a change for mistakes" },
  { name: "release-notes", description: "Write down what changed" },
];

const matches = (text: string, query: string) => text.toLowerCase().includes(query.toLowerCase());

/** A composer with everything: files, menus, and a line about what was sent. */
function Everything() {
  const [value, setValue] = useState("");
  const [attachments, setAttachments] = useState(ATTACHMENTS);
  const [sent, setSent] = useState("nothing");
  const [ran, setRan] = useState("none");
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const composerRef = useRef<HTMLFormElement>(null);
  const sources: TriggerMenuSource[] = [
    {
      character: "/",
      label: "Commands",
      emptyText: "No command matches",
      sections: (query) => [
        { id: "commands", label: "Commands", items: COMMANDS.filter(({ title }) => title.startsWith(query)).map((item) => ({ ...item, prefix: "/" })) },
      ],
      onPick: (item) => {
        setRan(item.title);
        return "";
      },
    },
    {
      character: "@",
      label: "Files",
      emptyText: "No file matches",
      sections: (query) => [
        { id: "files", label: "Files", items: FILES.filter((path) => matches(path, query)).map((path) => ({ id: path, title: path, icon: <FileIcon /> })) },
      ],
      onPick: (item) => `@${item.title} `,
    },
    {
      character: "$",
      label: "Skills",
      emptyText: "No skill matches",
      sections: (query) => [
        {
          id: "skills",
          label: "Skills",
          items: SKILLS.filter(({ name }) => matches(name, query)).map(({ name, description }) => ({ id: name, title: name, prefix: "$", description, icon: <SparklesIcon /> })),
        },
      ],
      onPick: (item) => `$${item.title} `,
    },
  ];
  const { composerProps } = useTriggerMenu({ value, onValueChange: setValue, sources, textareaRef, composerRef });
  return (
    <Stack gap={2}>
      <Composer
        ref={composerRef}
        textareaRef={textareaRef}
        label="Message"
        placeholder="Describe the task"
        value={value}
        onValueChange={setValue}
        onSubmit={(text) => {
          setSent(JSON.stringify(text));
          setValue("");
        }}
        onFiles={(files, source) =>
          setAttachments((current) => [
            ...current,
            ...files.map((file) => ({ id: `${source}-${file.name}`, name: file.name, kind: "file", size: file.size, status: "ready" as const })),
          ])
        }
        attachActions={[{ id: "project", label: "From project", onSelect: nothing }]}
        attachments={
          attachments.length > 0 ? (
            <AttachmentTray
              items={attachments}
              onRemove={(id) => setAttachments((current) => current.filter((item) => item.id !== id))}
              onRetry={(id) =>
                setAttachments((current) => current.map((item) => (item.id === id ? { ...item, status: "ready", error: undefined } : item)))
              }
            />
          ) : undefined
        }
        toolbarStart={
          <>
            <IconButton size="sm" label="Mode: agent" icon={<ChatIcon />} onClick={nothing} />
            <Text as="span" tone="muted">
              Agent · aidex
            </Text>
          </>
        }
        toolbarEnd={<Models />}
        {...composerProps}
      />
      <Text tone="muted">
        Sent: {sent}. Command: {ran}.
      </Text>
    </Stack>
  );
}

const PROVIDERS: ModelPickerProvider[] = [
  { id: "north", name: "North", brand: "openai", status: "ready" },
  { id: "south", name: "South", brand: "anthropic", status: "warning", statusText: "South answers slowly at the moment." },
  { id: "local", name: "This computer", brand: "ollama", status: "setup", statusText: "No local models yet.", kind: "local" },
  { id: "off", name: "Old account", brand: "mistral", status: "disabled", statusText: "This provider is turned off." },
  { id: "agent", name: "Agent runtime", brand: "omp", status: "error", statusText: "The runtime did not start.", kind: "runtime" },
];
const MODELS: ModelPickerModel[] = [
  { key: "north/large", providerId: "north", name: "Large", contextWindow: 400_000, badge: "new", capabilities: ["tools", "vision"] },
  { key: "north/small", providerId: "north", name: "Small", contextWindow: 128_000, badge: "default" },
  { key: "north/long", providerId: "north", name: "Large with a name that is much longer than the row it is shown in", contextWindow: 1_000_000 },
  { key: "north/closed", providerId: "north", name: "Closed", disabledReason: "Your account cannot use this model." },
  { key: "north/old", providerId: "north", name: "Old", legacy: true },
  { key: "south/fast", providerId: "south", name: "Fast", contextWindow: 200_000 },
  { key: "agent/any", providerId: "agent", name: "Any", unavailable: true },
];

function Models() {
  const anchorRef = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const [value, setValue] = useState<string | null>("north/small");
  const [favorites, setFavorites] = useState<ReadonlySet<string>>(new Set(["south/fast"]));
  const model = MODELS.find(({ key }) => key === value);
  return (
    <>
      <ModelPickerTrigger
        ref={anchorRef}
        open={open}
        onToggle={() => setOpen(!open)}
        model={model}
        provider={PROVIDERS.find(({ id }) => id === model?.providerId)}
      />
      <ModelPicker
        open={open}
        onOpenChange={setOpen}
        anchorRef={anchorRef}
        providers={PROVIDERS}
        models={MODELS}
        value={value}
        onValueChange={setValue}
        favorites={favorites}
        onToggleFavorite={(key) =>
          setFavorites((current) => {
            const next = new Set(current);
            if (!next.delete(key)) next.add(key);
            return next;
          })
        }
        onOpenProviderSetup={nothing}
        onManageProviders={nothing}
        jumpModifierLabel="Ctrl"
      />
    </>
  );
}

function Field({ label, ...props }: { label: string } & Partial<React.ComponentProps<typeof Composer>>) {
  const [value, setValue] = useState(props.value ?? "");
  return <Composer onSubmit={nothing} {...props} label={label} value={value} onValueChange={setValue} />;
}

export function Composing() {
  return (
    <Section title="Composer">
      <Everything />
      <Field label="Short message" size="compact" placeholder="Ask anything" onFiles={nothing} />
      <Field label="Blocked message" size="compact" value="Read the report" submitBlockedReason="Wait until the files are uploaded, or remove them." onFiles={nothing} attachDisabledReason="This agent cannot read files." />
      <Field label="Busy message" size="compact" value="Working on it" disabled toolbarEnd={<IconButton size="sm" label="Stop" icon={<StopIcon />} onClick={nothing} />} />
      <MessageAttachments
        onDownload={nothing}
        items={[
          { id: "1", name: "sketch.svg", kind: "image", src: PICTURE },
          { id: "2", name: "missing.png", kind: "image", status: "error" },
          { id: "3", name: "report.pdf", kind: "pdf", size: 3_400_000, pages: 12 },
          { id: "4", name: "limits.csv", kind: "text", size: 48_000, note: "Not sent to models", status: "loading" },
        ]}
      />
    </Section>
  );
}
