import { useNavigation } from "../../app/providers/navigation";
import { ConversationPage } from "./ConversationPage";

/** A thread, or an empty one that starts in the mode the route names. */
export function ThreadPage() {
  const { route } = useNavigation();
  return <ConversationPage initialMode={route.page === "agent" ? "agent" : "chat"} />;
}
