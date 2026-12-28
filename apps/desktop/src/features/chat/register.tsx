import { PlusIcon } from "@aidex/ui/icons";
import type { Register } from "../../app/feature";
import { ThreadPage } from "./ThreadPage";

export const register: Register = () => ({
  // One component for both, so a link that names the other mode keeps the open thread as it is.
  pages: { chat: ThreadPage, agent: ThreadPage },
  commands: [{ id: "new-thread", label: "New thread", Icon: PlusIcon, run: (shell) => shell.startNewSession() }],
});
