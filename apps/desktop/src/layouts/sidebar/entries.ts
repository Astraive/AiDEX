import type { SidebarEntry } from "../../app/feature";
import { pageTabs, tabOf, type Route, type TabbedPage } from "../../lib/routes";

/** Whether the page shown belongs to `entry`. */
export function isEntryActive({ route: own, pages }: SidebarEntry, route: Route): boolean {
  if (pages?.some((page) => page === route.page)) return true;
  if (own.page !== route.page) return false;
  // An entry without a tab stands for every tab of its page.
  return !own.tab || !(own.page in pageTabs) || own.tab === tabOf(route, own.page as TabbedPage);
}
