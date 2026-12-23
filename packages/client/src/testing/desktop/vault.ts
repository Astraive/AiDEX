import type { SecretKind, SecretMeta, VaultStatus } from "../../dto/vault";
import type { VaultMethods } from "../../methods/vault";
import { find, refuse, type Handlers } from "../handlers";
import { isoAgo, NOW, VAULT_ID, whileUnlocked, type DesktopState } from "./state";

/** Any other passphrase (or the recovery key below) opens the vault; this one is refused. */
export const WRONG_PASSPHRASE = "wrong passphrase";
const RECOVERY_KEY = "MOCK-7K2M-QW9P-3XRT-88VN-LDE4-55HC";

const secret = (name: string, kind: SecretKind, consumers: string[]): SecretMeta => ({
  secret_ref: { vault_id: VAULT_ID, secret_id: `sec_${name}` },
  name,
  kind,
  created_at: isoAgo(60 * 24 * 9),
  updated_at: isoAgo(60 * 24 * 2),
  policy: { allowed_consumers: consumers },
});

export function vaultHandlers(state: DesktopState): Handlers<VaultMethods> {
  let secrets: SecretMeta[] = state.empty
    ? []
    : [
        secret("anthropic-key", "api_key", ["provider:anthropic"]),
        secret("openai-key", "api_key", ["provider:openai"]),
        secret("github-token", "token", ["mcp:github"]),
      ];

  const status = (): VaultStatus => {
    if (state.vault === "missing") return { state: "missing" };
    const known = { vault_id: VAULT_ID, has_recovery_key: true, idle_lock_secs: 1800 };
    if (state.vault === "locked") return { state: "locked", ...known };
    return {
      state: "unlocked",
      ...known,
      secrets: secrets.length,
      unlocked_by: "passphrase",
      unlocked_at: new Date(NOW).toISOString(),
    };
  };
  const unlock = () => {
    state.vault = "unlocked";
    state.events.emit({ type: "vault.unlocked", data: { vault_id: VAULT_ID } });
  };

  return {
    "vault.status": status,
    "vault.init": ({ recovery }) => {
      if (state.vault !== "missing") refuse("conflict", "a vault already exists here; nothing was changed", {
          reason: "vault_exists",
        });
      unlock();
      return {
        state: "unlocked",
        vault_id: VAULT_ID,
        ...(recovery ? { recovery_key: RECOVERY_KEY } : {}),
      };
    },
    "vault.unlock": (params) => {
      if (state.vault === "missing")
        refuse("not_found", "no vault exists on this drive", { reason: "vault_not_found" });
      if ("passphrase" in params && params.passphrase === WRONG_PASSPHRASE)
        refuse("vault_locked", "wrong passphrase", { reason: "wrong_passphrase" });
      unlock();
      return status();
    },
    "vault.lock": () => lockVault(state),
    ...whileUnlocked<Handlers<VaultMethods>>(state, {
      "vault.secret.list": () => ({ secrets, managed: [] }),
      "vault.secret.set": ({ name, kind = "generic", consumers }) => {
        const saved = secret(name, kind, consumers);
        secrets = [...secrets.filter((existing) => existing.name !== name), saved];
        return saved;
      },
      "vault.secret.delete": ({ name }) => {
        const deleted = find(secrets, (existing) => existing.name === name, "secret");
        secrets = secrets.filter((existing) => existing !== deleted);
        return { deleted };
      },
      "vault.passphrase.change": () => ({ changed: true }),
    }),
  };
}

/** Lock the vault as `vault.lock` does, from the app or outside it. */
export function lockVault(state: DesktopState) {
  const was_unlocked = state.vault === "unlocked";
  if (state.vault === "missing")
    refuse("not_found", "no vault exists on this drive", { reason: "vault_not_found" });
  state.vault = "locked";
  if (was_unlocked) state.events.emit({ type: "vault.locked", data: { vault_id: VAULT_ID } });
  return { state: "locked" as const, was_unlocked, revoked_handles: 0 };
}
