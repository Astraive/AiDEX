import { SidebarGroup } from "@aidex/ui/shell";
import { useThreads } from "../../app/providers/threads";
import { ThreadList } from "./ThreadList";

/** Threads in no project and no space. */
export function ChatsGroup() {
  const { groups } = useThreads();
  return (
    <SidebarGroup title="Chats">
      <ThreadList threads={groups.chats} limit={10} />
    </SidebarGroup>
  );
}
