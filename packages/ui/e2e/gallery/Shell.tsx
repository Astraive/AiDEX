import { useEffect, useRef, useState } from "react";
import { Dialog } from "../../src/components/overlay";
import { FolderIcon, MoreHorizontalIcon, PanelLeftIcon, PanelRightIcon, PlusIcon, SearchIcon } from "../../src/icons";
import {
  Button,
  IconButton,
  Menu,
  MenuItem,
  MenuPopup,
  MenuTrigger,
  Stack,
  Text,
  TextArea,
  TextField,
} from "../../src/primitives";
import {
  Brand,
  panelDockViewport,
  ShellFrame,
  ShellHeader,
  ShellSidebar,
  SIDEBAR_DEFAULT_WIDTH,
  SidebarBranch,
  sidebarDockViewport,
  SidebarDrop,
  SidebarFooter,
  SidebarGroup,
  SidebarLink,
  SidebarNote,
  SidebarTitle,
  SidePanel,
  ThreadRow,
  type ThreadStatus,
} from "../../src/shell";
import { Layers } from "./Overlays";

type Thread = { title: string; status?: ThreadStatus; time?: string; unread?: boolean; pinned?: boolean };

const PROJECT_THREADS: Thread[] = [
  { title: "Fix the token refresh race in the middleware", status: { tone: "working", label: "Working for 42s" } },
  { title: "Add rate limits", status: { tone: "attention", label: "Needs approval" }, unread: true },
  { title: "Run the tests", status: { tone: "failed", label: "Failed" }, time: "1h" },
  { title: "Write release notes", status: { tone: "finished", label: "Finished" }, time: "2h", unread: true },
  { title: "Update the lockfile", status: { tone: "paused", label: "Paused" }, time: "3h" },
];

/** A window that is at least `width` CSS px wide. */
function useWiderThan(width: number) {
  const [wide, setWide] = useState(() => innerWidth >= width);
  useEffect(() => {
    const read = () => setWide(innerWidth >= width);
    read();
    addEventListener("resize", read);
    return () => removeEventListener("resize", read);
  }, [width]);
  return wide;
}

/** The desktop frame with every kind of row, a panel, and a menu and a dialog opened from the sidebar. */
export function Shell() {
  const [width, setWidth] = useState(SIDEBAR_DEFAULT_WIDTH);
  const docked = useWiderThan(sidebarDockViewport(width));
  const panelDocks = useWiderThan(panelDockViewport(docked ? width : 0));
  const [sidebarOpen, setSidebarOpen] = useState(docked);
  useEffect(() => setSidebarOpen(docked), [docked]);
  const [panelWidth, setPanelWidth] = useState<number>();
  const [panelOpen, setPanelOpen] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const [tab, setTab] = useState("changes");
  const [asking, setAsking] = useState(false);
  const [project, setProject] = useState(true);
  const [otherProject, setOtherProject] = useState(false);
  const [current, setCurrent] = useState(PROJECT_THREADS[0].title);
  const [dragged, setDragged] = useState<string>();
  const [moved, setMoved] = useState<string>();
  const sidebarToggle = useRef<HTMLButtonElement>(null);
  const panelToggle = useRef<HTMLButtonElement>(null);

  const rows = (threads: Thread[]) =>
    threads.map((thread) => (
      <ThreadRow
        key={thread.title}
        {...thread}
        active={current === thread.title}
        onSelect={() => setCurrent(thread.title)}
        drag={{ onStart: () => setDragged(thread.title), onEnd: () => setDragged(undefined) }}
        menu={
          <Menu>
            <MenuTrigger
              render={<IconButton size="sm" label={`Options for ${thread.title}`} tooltip="Options" icon={<MoreHorizontalIcon />} />}
            />
            <MenuPopup>
              <MenuItem onClick={() => setAsking(true)}>Rename</MenuItem>
            </MenuPopup>
          </Menu>
        }
      />
    ));

  return (
    <ShellFrame
      sidebar={{
        mode: docked ? "docked" : "floating",
        open: sidebarOpen,
        onOpenChange: setSidebarOpen,
        width,
        onResizeEnd: setWidth,
        onResetWidth: () => setWidth(SIDEBAR_DEFAULT_WIDTH),
        toggleRef: sidebarToggle,
        content: (
          <ShellSidebar
            label="Main navigation"
            header={
              <>
                <SidebarTitle
                  actions={<IconButton size="sm" label="Hide sidebar" icon={<PanelLeftIcon />} onClick={() => setSidebarOpen(false)} />}
                >
                  <Brand size="md" />
                </SidebarTitle>
                <SidebarGroup label="Start">
                  <SidebarLink label="New thread" icon={<PlusIcon />} shortcut="Ctrl+N" onSelect={() => setCurrent("")} />
                  <SidebarLink label="Search" icon={<SearchIcon />} count={3} countLabel="results" onSelect={() => setCurrent("")} />
                </SidebarGroup>
              </>
            }
            footer={
              <SidebarFooter actions={<IconButton size="sm" label="Add" icon={<PlusIcon />} />}>
                <Text>Drive</Text>
              </SidebarFooter>
            }
          >
            <SidebarGroup title="Projects" actions={<IconButton size="sm" label="Add project" icon={<PlusIcon />} />}>
              <SidebarBranch
                label="finapp-web"
                icon={<FolderIcon />}
                open={project}
                onOpenChange={setProject}
                active={PROJECT_THREADS.some(({ title }) => title === current)}
                actions={
                  <Menu>
                    <MenuTrigger render={<IconButton size="sm" label="Sidebar menu" icon={<MoreHorizontalIcon />} />} />
                    <MenuPopup>
                      <MenuItem onClick={() => setAsking(true)}>Rename</MenuItem>
                    </MenuPopup>
                  </Menu>
                }
              >
                {rows(PROJECT_THREADS)}
              </SidebarBranch>
              <SidebarBranch
                label="lattice-graph"
                attention={otherProject ? undefined : "Needs approval"}
                icon={<FolderIcon />}
                open={otherProject}
                onOpenChange={setOtherProject}
                actions={<IconButton size="sm" label="New thread in lattice-graph" icon={<PlusIcon />} />}
                onDrop={dragged ? () => setMoved(`${dragged} into lattice-graph`) : undefined}
              >
                {rows([{ title: "Plan the graph sync", status: { tone: "attention", label: "Needs approval" } }])}
              </SidebarBranch>
              <SidebarBranch label="old-drive" note="Unavailable" icon={<FolderIcon />} open={false} onOpenChange={() => {}}>
                {null}
              </SidebarBranch>
              {dragged ? <SidebarDrop label="No project" onDrop={() => setMoved(`${dragged} out`)} /> : null}
              {moved ? <SidebarNote>Moved {moved}</SidebarNote> : null}
            </SidebarGroup>
            <SidebarGroup title="Chats">
              {rows([{ title: "Explain exFAT journaling", time: "1d", pinned: true }])}
              <SidebarNote>Nothing else here.</SidebarNote>
              <SidebarNote tone="danger">Older chats could not be read.</SidebarNote>
            </SidebarGroup>
          </ShellSidebar>
        ),
      }}
      panel={{
        mode: panelDocks ? "docked" : "floating",
        open: panelOpen,
        expanded,
        onOpenChange: setPanelOpen,
        width: panelWidth,
        onResizeEnd: setPanelWidth,
        onResetWidth: () => setPanelWidth(undefined),
        toggleRef: panelToggle,
        content: (
          <SidePanel
            label="Thread panel"
            tabs={[
              { value: "changes", label: "Changes", count: 2 },
              { value: "plan", label: "Plan and tasks" },
            ]}
            value={tab}
            onValueChange={setTab}
            expanded={expanded}
            onExpandedChange={setExpanded}
            onClose={() => setPanelOpen(false)}
          >
            <Text>{tab === "changes" ? "Two files changed" : "Nothing planned"}</Text>
          </SidePanel>
        ),
      }}
      header={
        <ShellHeader
          start={
            sidebarOpen && docked ? null : (
              <IconButton
                ref={sidebarToggle}
                size="sm"
                label="Show sidebar"
                icon={<PanelLeftIcon />}
                onClick={() => setSidebarOpen(true)}
              />
            )
          }
          crumbs={[{ label: "Finance" }, { label: "finapp-web", icon: <FolderIcon />, onSelect: () => setProject(true) }]}
          actions={
            <IconButton
              ref={panelToggle}
              size="sm"
              label="Panel"
              icon={<PanelRightIcon />}
              aria-expanded={panelOpen}
              onClick={() => setPanelOpen(!panelOpen)}
            />
          }
        />
      }
    >
      <Stack gap={3}>
        <Text>{current || "New thread"}</Text>
        <Layers />
        <TextArea label="Message" />
        <Button>Send</Button>
      </Stack>
      <Dialog open={asking} title="Rename" onClose={() => setAsking(false)}>
        <TextField label="New name" />
      </Dialog>
    </ShellFrame>
  );
}
