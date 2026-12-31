import { ClockIcon } from "@aidex/ui/icons";
import type { Register } from "../../app/feature";
import { ChatsGroup } from "../../layouts/sidebar/ChatsGroup";
import { AllThreadsPage } from "./AllThreadsPage";

const allThreads = { id: "all-threads" as const, label: "All threads", Icon: ClockIcon };

export const register: Register = () => ({
  pages: { history: AllThreadsPage },
  sidebar: [{ ...allThreads, route: { page: "history" } }],
  SidebarGroup: ChatsGroup,
  commands: [{ ...allThreads, run: ({ navigate }) => navigate({ page: "history" }) }],
});
