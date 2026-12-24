import type {
  PassphraseChangeParams,
  SecretList,
  SecretMeta,
  SecretSetParams,
  VaultInitParams,
  VaultInitResult,
  VaultLockResult,
  VaultStatus,
  VaultUnlockParams,
} from "../dto/vault";

/** The encrypted vault and value-free secret metadata. */
export type VaultMethods = {
  "vault.secret.set": { params: SecretSetParams; result: SecretMeta };
  "vault.secret.list": { params: undefined; result: SecretList };
  /** Refused for `managed` records; the result describes the deleted secret. */
  "vault.secret.delete": { params: { name: string }; result: { deleted: SecretMeta } };
  "vault.passphrase.change": {
    params: PassphraseChangeParams;
    result: { changed: boolean };
  };
  "vault.status": { params: undefined; result: VaultStatus };
  "vault.init": { params: VaultInitParams; result: VaultInitResult };
  "vault.unlock": { params: VaultUnlockParams; result: VaultStatus };
  "vault.lock": { params: undefined; result: VaultLockResult };
};
