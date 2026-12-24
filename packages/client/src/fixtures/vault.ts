import type { RpcParams, RpcResult } from "../rpc";

const secret = {
  created_at: "2026-10-12T18:03:06.707Z",
  kind: "api_key",
  name: "contract-fixture",
  policy: { allowed_consumers: ["provider:fixture", "process:web"] },
  secret_ref: {
    secret_id: "sec_01M4RMGNJKYRMEAE6HC9HPR3M7",
    vault_id: "vault_01M4RMGCSD6D55D655M71PDV96",
  },
  updated_at: "2026-10-12T18:03:06.707Z",
} satisfies RpcResult<"vault.secret.set">;

export const vaultSecretSet = secret;
/** `managed` names the records AiDEX owns (the managed-record guard); a fresh drive has none. */
export const vaultSecretList = {
  secrets: [secret],
  managed: [],
} satisfies RpcResult<"vault.secret.list">;
export const vaultSecretDelete = { deleted: secret } satisfies RpcResult<"vault.secret.delete">;
export const vaultPassphraseChange = {
  old_passphrase: "fixture passphrase only",
  new_passphrase: "another fixture passphrase",
} satisfies RpcParams<"vault.passphrase.change">;
