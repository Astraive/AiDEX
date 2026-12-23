// A mock desktop host for unit tests, asked the way the bridge asks it.
import assert from "node:assert/strict";
import type { EventEnvelope } from "../../dto/daemon";
import type { BridgeErrorPayload } from "../../errors";
import type { RpcMethod, RpcParams, RpcResult } from "../../rpc";
import { createDesktopHost } from "./host";
import type { DesktopScenario } from "./options";

export function open(scenario: DesktopScenario = "live") {
  const events: EventEnvelope["event"][] = [];
  const host = createDesktopHost(
    { scenario },
    {
      notification: ({ method, data }) => {
        if (method === "events.event") events.push((data as EventEnvelope).event);
      },
      ended: () => undefined,
    },
  );
  const call = <M extends RpcMethod>(method: M, params?: RpcParams<M>) =>
    host.invoke("rpc_call", { method, params: params ?? null }) as Promise<RpcResult<M>>;
  const refusal = async (method: RpcMethod, params?: unknown): Promise<BridgeErrorPayload> =>
    host.invoke("rpc_call", { method, params }).then(
      () => assert.fail(`${method} was answered`),
      (error: BridgeErrorPayload) => error,
    );
  /** Collects in `events` what the page's stream of one conversation gets. */
  const follow = (session_id: string) =>
    host.invoke("rpc_subscribe", {
      method: "events.subscribe",
      params: { after: 0, filter: { session_id } },
    });
  return { host, call, refusal, events, follow };
}
