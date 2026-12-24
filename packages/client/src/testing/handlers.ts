// Shared by the desktop and installer mock hosts: handlers typed by a method map, and refusals in
// the shape the Rust side rejects with.
import type { BridgeErrorPayload, ServiceErrorCode } from "../errors";

type Entry = { params: unknown; result: unknown };

/** Answers for some methods of `Methods`, each checked against its typed params and result. */
export type Handlers<Methods> = {
  [M in keyof Methods]?: Methods[M] extends Entry
    ? (params: Methods[M]["params"]) => Methods[M]["result"]
    : never;
};

/** What the host looks up at run time, once the typed handlers are merged. */
export type HandlerTable = Partial<Record<string, (params: unknown) => unknown>>;

/** Daemon error names the mock answers with, as in crates/aidexd/src/errors.rs. */
const daemonErrors = {
  method_not_found: [-32601, "not_found"],
  invalid_params: [-32602, "invalid_argument"],
  internal: [-32603, "internal"],
  invalid_argument: [-32001, "invalid_argument"],
  not_found: [-32002, "not_found"],
  conflict: [-32004, "conflict"],
  unavailable: [-32006, "unavailable"],
  vault_locked: [-32020, "permission_denied"],
  policy_denied: [-32021, "permission_denied"],
} as const satisfies Record<string, readonly [number, ServiceErrorCode]>;

/** Refuse a command the way the bridge does; `payload` is the whole rejection. */
export function reject(payload: BridgeErrorPayload): never {
  throw payload;
}

/** Refuse a daemon call the way `rpc_call` does. */
export function refuse(kind: keyof typeof daemonErrors, message: string, data?: unknown): never {
  const [rpc_code, code] = daemonErrors[kind];
  return reject({ code, kind, rpc_code, message, ...(data === undefined ? {} : { data }) });
}

/** The record with this id, or the daemon's `not_found`. */
export function find<T>(records: readonly T[], matches: (record: T) => boolean, what: string): T {
  return records.find(matches) ?? refuse("not_found", `${what} not found`);
}

/** One page of `records`, with the paging fields the daemon adds. */
export function pageOf<T>(records: readonly T[], params?: { offset?: number; limit?: number }) {
  const offset = params?.offset ?? 0;
  const end = offset + (params?.limit ?? records.length);
  const next_offset = end < records.length ? end : null;
  return {
    items: records.slice(offset, end),
    total: records.length,
    page: { offset, next_offset, truncated: next_offset !== null },
  };
}
