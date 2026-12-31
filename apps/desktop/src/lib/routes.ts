/**
 * Every name a link can use. `home`, `execution`, `review`, `checkpoints` and `remote` have no page of
 * their own any more: `resolveRoute` (places.ts) says where they lead now.
 */
export const pageIds = [
  "home",
  "workspaces",
  "workspace-create",
  "workspace",
  "spaces",
  "space-create",
  "space",
  "chat",
  "agent",
  "execution",
  "review",
  "history",
  "checkpoints",
  "agents",
  "agent-config",
  "models",
  "model",
  "extensions",
  "security",
  "remote",
  "settings",
] as const;

export type PageId = (typeof pageIds)[number];

/**
 * `tab` selects a section within a page; `id` names the record a page shows (workspace, space, conversation,
 * agent, model). For `space-create` it is the thread that moves into the new space.
 */
export type Route = { page: PageId; tab?: string; id?: string };

/** Tabs available on pages that have sections, in display order. The first is the default. */
export const pageTabs = {
  workspace: ["overview", "files", "git", "environment", "sessions", "memory"],
  space: ["threads", "settings"],
  models: ["providers", "local"],
  extensions: ["skills", "mcp", "plugins", "web"],
  security: ["overview", "vault", "sandbox", "approvals"],
  settings: ["appearance", "shortcuts", "drive", "updates", "diagnostics"],
} as const satisfies Partial<Record<PageId, readonly string[]>>;

export type TabbedPage = keyof typeof pageTabs;
export type PageTab<Page extends TabbedPage> = (typeof pageTabs)[Page][number];

/** Reads a route's tab for a tabbed page, falling back to the first tab when absent or unknown. */
export function tabOf<Page extends TabbedPage>(
  route: Route,
  page: Page,
): PageTab<Page> {
  const tabs: readonly string[] = pageTabs[page];
  return (
    route.tab && tabs.includes(route.tab) ? route.tab : tabs[0]
  ) as PageTab<Page>;
}

/** Pages whose tabs are sections with an entry of their own in the settings navigation. */
const sectionPages: ReadonlySet<PageId> = new Set(["settings", "security", "models"]);

/**
 * Whether the page is there to start a thread, so its message field takes the focus: an empty thread, or
 * a space without a tab. A link to look around in a space names the tab.
 */
export const startsThread = ({ page, id, tab }: Route): boolean =>
  id ? page === "space" && !tab : page === "chat" || page === "agent";

/**
 * Identity of the screen a route shows. Changing it remounts the page, resets scroll, and moves focus
 * to the new title; tabs within a page and in-page selections (a provider, a skill, an MCP server, or
 * a plugin) keep the same identity. A thread is the same screen whichever mode opened it.
 */
export function screenKeyOf(route: Route): string {
  const { page, id } = route;
  if (page === "chat" || page === "agent") return id ? `thread:${id}` : `thread:new:${page}`;
  if (sectionPages.has(page)) return `${page}:${tabOf(route, page as TabbedPage)}`;
  return page === "extensions" || page === "history" ? page : `${page}:${id ?? ""}`;
}
