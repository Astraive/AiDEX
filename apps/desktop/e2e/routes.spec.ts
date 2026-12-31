import path from "node:path";
import type { DesktopScenario } from "@aidex/client/testing";
import { pageIds, pageTabs, type Route } from "../src/lib/routes";
import {
  enterWorkspace,
  expect,
  mainNavigation,
  openRoute,
  settled,
  shotsDir,
  sizes,
  test,
} from "./fixtures";

const scenarios: DesktopScenario[] = ["live", "empty", "locked", "setup", "no-drive", "errors"];

/** Records the pages that show one are opened with (packages/client/src/testing/desktop). */
const records: Partial<Record<string, string[]>> = {
  workspace: ["wsp_01FINAPP", "wsp_01OLD"],
  chat: ["session_CHAT", "session_MISSING"],
  agent: [
    "session_AGENT",
    "session_COMMAND",
    "session_APPROVAL",
    "session_PLAN",
    "session_FAILED",
  ],
  execution: ["session_AGENT"],
  review: ["session_AGENT"],
  checkpoints: ["session_AGENT"],
  "agent-config": ["native"],
  model: ["anthropic/claude-sonnet"],
  space: ["spc_01LAUNCH", "spc_01OFFSITE", "spc_MISSING"],
  "space-create": ["session_NOTES"],
};

/** Every page the app declares, on its own, with each record, and on each tab. */
const routes: Route[] = pageIds.flatMap((page): Route[] => {
  const ids = [undefined, ...(records[page] ?? [])];
  const tabs: readonly (string | undefined)[] =
    page in pageTabs ? pageTabs[page as keyof typeof pageTabs] : [undefined];
  return ids.flatMap((id) =>
    tabs.map((tab) => ({ page, ...(id ? { id } : {}), ...(tab ? { tab } : {}) })),
  );
});

const nameOf = ({ page, id, tab }: Route): string =>
  [page, id, tab].filter(Boolean).join("-").replace(/\W+/g, "-");

for (const { width, height } of sizes)
  for (const scenario of scenarios)
    for (const theme of scenario === "live" ? (["dark", "light"] as const) : (["dark"] as const))
      test(`every route loads: ${scenario}, ${width}x${height}, ${theme}`, async ({
        page,
        open,
      }) => {
        test.setTimeout(180_000);
        const shots = path.join(shotsDir(width, height, theme), scenario);

        await page.setViewportSize({ width, height });
        await page.emulateMedia({ colorScheme: theme, reducedMotion: "reduce" });
        await open({ scenario, theme });
        await enterWorkspace(page);

        for (const route of routes)
          await test.step(nameOf(route), async () => {
            await openRoute(page, route);
            await settled(page);
            await expect.soft(mainNavigation(page)).toBeVisible();
            await expect.soft(page.getByRole("main")).toBeVisible();
            await expect.soft(page.getByRole("heading").first()).toBeVisible();
            await page.screenshot({ path: path.join(shots, `${nameOf(route)}.png`) });
          });
      });
