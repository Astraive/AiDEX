import type { Approval, SessionDetail, ToolCall } from "../../dto/sessions";
import type { Space } from "../../dto/spaces";
import type { EventLog } from "../events";
import { refuse, type HandlerTable } from "../handlers";
import type { DesktopScenario } from "./options";

/** A call a run asks approval for, and what running it comes to. */
export type PendingCall = {
  call: ToolCall;
  approval: Approval;
  /** The result that is saved, or the error that fails the run. */
  outcome: { result: string } | { error: string };
};
/** A call that runs without asking. */
export type FreeCall = { call: ToolCall; approval?: undefined };

/** What the daemon seals of a space. What depends on the conversations in it is added to an answer. */
export type SpaceRecord = Omit<Space, "conversations" | "delete_fingerprint">;

/** What the domains share. Records a single domain owns live in its own file. */
export type DesktopState = {
  /** Changes only when a drive is chosen. */
  scenario: DesktopScenario;
  readonly theme: "dark" | "light";
  /** The drive holds no records. */
  readonly empty: boolean;
  vault: "missing" | "locked" | "unlocked";
  /** The reason of an emergency stop in effect. */
  emergencyStop?: string;
  /** Newest first. Runs, approvals and checkpoints are the ones inside their conversation. */
  conversations: SessionDetail[];
  /** What each run still has to handle, in order: it asks for one approval at a time. */
  readonly pendingCalls: Map<string, (PendingCall | FreeCall)[]>;
  /** Newest first. */
  spaces: SpaceRecord[];
  /** Ids of spaces whose record does not open any more. */
  readonly spoiledSpaces: Set<string>;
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

/** No run starts or resumes during an emergency stop. */
export function requireNoStop({ emergencyStop: reason }: DesktopState): void {
  if (reason !== undefined)
    refuse("policy_denied", `an emergency stop is in effect (${reason}); resume operations first`, {
      reason: "emergency_stop",
    });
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
