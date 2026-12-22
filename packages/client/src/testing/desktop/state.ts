import type { SessionDetail } from "../../dto/sessions";
import type { EventLog } from "../events";
import { refuse, type HandlerTable } from "../handlers";
import type { DesktopScenario } from "./options";

/** What the domains share. Records a single domain owns live in its own file. */
export type DesktopState = {
  readonly scenario: DesktopScenario;
  readonly theme: "dark" | "light";
  /** The drive holds no records. */
  readonly empty: boolean;
  vault: "missing" | "locked" | "unlocked";
  /** Newest first. Runs, approvals and checkpoints are the ones inside their conversation. */
  conversations: SessionDetail[];
  readonly events: EventLog;
};

export const VAULT_ID = "vault_01MOCK";

/** Times are relative to when the host started, so lists always show recent activity. */
export const NOW = Date.now();
export const msAgo = (minutes: number): number => NOW - minutes * 60_000;
export const isoAgo = (minutes: number): string => new Date(msAgo(minutes)).toISOString();

export function requireVault(state: DesktopState): void {
  if (state.vault === "locked") refuse("vault_locked", "the vault is locked", { reason: "locked" });
  if (state.vault === "missing")
    refuse("not_found", "no vault exists on this drive", { reason: "vault_not_found" });
}

/** The same handlers, answering only while the vault is unlocked. */
export function whileUnlocked<H extends object>(state: DesktopState, handlers: H): H {
  const table = handlers as HandlerTable;
  return Object.fromEntries(
    Object.entries(table).map(([method, handler]) => [
      method,
      (params: unknown) => {
        requireVault(state);
        return handler?.(params);
      },
    ]),
  ) as H;
}
