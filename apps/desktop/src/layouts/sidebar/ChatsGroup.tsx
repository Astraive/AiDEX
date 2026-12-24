import { SidebarGroup } from "@aidex/ui/shell";
import { useThreads } from "../../app/providers/threads";
import { ReadNotes } from "./ReadNotes";
import { ThreadList } from "./ThreadList";

/** Threads in no project and no space. */
export function ChatsGroup() {
  const { threads, groups } = useThreads();
  return (
    <SidebarGroup title="Chats">
      <ReadNotes what="Threads" list={threads} />
      <ThreadList threads={groups.chats} limit={10} />
    </SidebarGroup>
  );
}
