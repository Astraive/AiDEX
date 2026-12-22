import type { AuthMethods } from "../../methods/auth";
import { refuse, type Handlers } from "../handlers";
import type { DesktopState } from "./state";

export function authHandlers(state: DesktopState): Handlers<AuthMethods> {
  return {
    "auth.status": ({ provider_id = "openai" }) => {
      if (state.vault === "locked")
        refuse("vault_locked", "Unlock the vault before using ChatGPT sign-in.", {
          reason: "vault_locked",
        });
      if (state.vault === "missing")
        refuse("unavailable", "ChatGPT sign-in is unavailable. Try again.", {
          reason: "auth_unavailable",
        });
      return { state: "disconnected", provider_id, account_label: null, error: null };
    },
  };
}
