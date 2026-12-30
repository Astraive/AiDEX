import { useNavigation } from "../../app/providers/navigation";
import { ThreadView } from "./thread/ThreadView";

/** A thread, or an empty one that starts in the mode the route names. */
export function ThreadPage() {
  const { route } = useNavigation();
  return <ThreadView initialMode={route.page === "agent" ? "agent" : "chat"} />;
}
