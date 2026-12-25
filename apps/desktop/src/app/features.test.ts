import assert from "node:assert/strict";
import { existsSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, it } from "node:test";
import { resolveRoute, viewOf } from "../lib/places";
import { pageIds, pageTabs, type PageId, type Route, type TabbedPage } from "../lib/routes";
import { modelRoute } from "../features/model-manager/modelRoute";
import { isEntryActive } from "../layouts/sidebar/entries";
import { commands, pages, panelTabs, registry, settingsSections, sidebarEntries } from "./features";

const folder = join(__dirname, "../features");
const routesOf = (page: PageId): Route[] =>
  page in pageTabs ? pageTabs[page as TabbedPage].map((tab) => ({ page, tab })) : [{ page }];
const everyRoute = pageIds.flatMap(routesOf);

describe("the registered features", () => {
  it("are every folder of src/features", () => {
    const folders = readdirSync(folder, { withFileTypes: true })
      .filter((entry) => entry.isDirectory())
      .map(({ name }) => name);
    assert.deepEqual(folders.sort(), Object.keys(registry).sort());
    for (const name of folders) assert.ok(existsSync(join(folder, name, "register.tsx")), `${name} has a register.tsx`);
  });

  it("have a page for every place a link can lead to, and a tab for every panel", () => {
    for (const route of everyRoute) {
      const place = resolveRoute(route);
      assert.equal(typeof pages[place.route.page], "function", `${route.page} has a page`);
      if (place.panel) assert.ok(panelTabs.some(({ id }) => id === place.panel), `${place.panel} is a tab`);
    }
  });

  it("give what they add ids of its own", () => {
    for (const list of [sidebarEntries, panelTabs, settingsSections, commands]) {
      assert.equal(new Set(list.map(({ id }) => id)).size, list.length);
    }
  });

  it("list each place of the settings exactly once in their navigation", () => {
    const routes = everyRoute.map((route) => resolveRoute(route).route).filter((route) => viewOf(route) === "settings");
    for (const route of routes) {
      const active = settingsSections.filter((section) => isEntryActive(section, route));
      assert.equal(active.length, 1, `${route.page} ${route.tab ?? ""}`);
    }
    for (const section of settingsSections) assert.equal(viewOf(section.route), "settings");
  });

  it("list the details of a model under where they were opened", () => {
    const under = (route: Route) => settingsSections.filter((section) => isEntryActive(section, route)).map(({ id }) => id);
    assert.deepEqual(under({ page: "model", id: "anthropic/claude-sonnet" }), ["providers"]);
    assert.deepEqual(under(modelRoute("anthropic/claude-sonnet", "providers")), ["providers"]);
    assert.deepEqual(under(modelRoute("local-llama/qwen", "local")), ["local-models"]);
  });
});
