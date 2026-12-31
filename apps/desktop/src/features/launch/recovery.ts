// A recovery key is shown once. This notes, for this window, that one was made and not yet confirmed as
// saved, so a reload says so instead of carrying on as if it had been. The key itself is never stored.

const PENDING = "aidex.recovery.pending";

type Store = Pick<Storage, "getItem" | "setItem" | "removeItem">;

export const markUnconfirmed = (store: Store, vaultId: string): void => store.setItem(PENDING, vaultId);

export const isUnconfirmed = (store: Store, vaultId: string | undefined): boolean =>
  !!vaultId && store.getItem(PENDING) === vaultId;

export const confirmRecovery = (store: Store): void => store.removeItem(PENDING);
