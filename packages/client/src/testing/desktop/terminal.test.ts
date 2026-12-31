import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { TerminalAttached, TerminalStreamNotification } from "../../dto/terminal";
import type { RpcMethod, RpcParams, RpcResult } from "../../rpc";
import { createDesktopHost } from "./host";
import { open } from "./openHost";

const size = { cols: 80, rows: 24 };

/** A host whose terminal streams are collected by their subscription. */
function openStreams() {
  const streams = new Map<string, TerminalStreamNotification[]>();
  const ended: string[] = [];
  const host = createDesktopHost(
    {},
    {
      notification: ({ subscription, method, data }) => {
        const stream = streams.get(subscription) ?? [];
        streams.set(subscription, [...stream, { method, data } as TerminalStreamNotification]);
      },
      ended: ({ subscription }) => ended.push(subscription),
    },
  );
  const call = <M extends RpcMethod>(method: M, params?: RpcParams<M>) =>
    host.invoke("rpc_call", { method, params: params ?? null }) as Promise<RpcResult<M>>;
  const attach = (terminal_id: string, after?: number) =>
    host.invoke("rpc_subscribe", {
      method: "terminal.attach",
      params: { terminal_id, after },
    }) as Promise<{ subscription: string; initial: TerminalAttached }>;
  /** What a stream wrote, checked to have no gap and nothing twice. */
  const read = (subscription: string, place = 0) => {
    let text = "";
    for (const { method, data } of streams.get(subscription) ?? []) {
      if (method !== "terminal.output") continue;
      assert.equal(data.from, place);
      place = data.seq;
      text += data.data;
    }
    return text;
  };
  return { host, call, attach, read, streams, ended };
}

describe("terminals of the mock host", () => {
  it("gives a client that attaches again exactly what it missed", async () => {
    const { host, call, attach, read, streams, ended } = openStreams();
    const { id, status } = await call("terminal.open", size);
    assert.equal(status, "running");
    const first = await attach(id);
    await call("terminal.write", { terminal_id: id, data: "echo häx\x7f\r" });
    assert.match(read(first.subscription), /echo häx[\b] [\b]\r\nhä\r\nPS .+> $/);
    const [last] = (streams.get(first.subscription) ?? []).slice(-1);
    await host.invoke("rpc_unsubscribe", { subscription: first.subscription });
    await call("terminal.write", { terminal_id: id, data: "exit 3\r" });

    const again = await attach(id, last.data.seq);
    assert.equal(read(again.subscription, last.data.seq), "exit 3\r\n");
    const whole = await attach(id);
    assert.equal(
      read(whole.subscription),
      read(first.subscription) + read(again.subscription, last.data.seq),
    );
    assert.deepEqual(streams.get(again.subscription)?.at(-1), {
      method: "terminal.exited",
      data: { seq: again.initial.seq, exit: { code: 3, signal: null } },
    });
    assert.deepEqual(ended, [again.subscription, whole.subscription]);
  });

  it("ends terminals on an emergency stop and opens none until it is lifted", async () => {
    const { call, attach, streams, ended } = openStreams();
    const { id } = await call("terminal.open", size);
    const { subscription } = await attach(id);
    await call("emergency.stop", {});
    assert.equal(streams.get(subscription)?.at(-1)?.method, "terminal.exited");
    assert.deepEqual(ended, [subscription]);
    const { terminals } = await call("terminal.list");
    assert.deepEqual(
      terminals.map((terminal) => terminal.status),
      ["exited"],
    );
    await assert.rejects(call("terminal.open", size), { kind: "policy_denied" });
    await call("emergency.resume");
    assert.equal((await call("terminal.open", size)).status, "running");
    await call("terminal.close", { terminal_id: id });
    assert.equal((await call("terminal.list")).terminals.length, 1);
  });

  it("refuses what the daemon refuses", async () => {
    const { call, refusal } = open();
    const reason = async (method: RpcMethod, params: unknown) =>
      ((await refusal(method, params)).data as { reason: string }).reason;
    assert.equal(await reason("terminal.open", { cols: 1, rows: 24 }), "invalid_size");
    assert.equal(
      (await refusal("terminal.open", { ...size, workspace_id: "nowhere" })).kind,
      "not_found",
    );
    assert.equal((await open("empty").refusal("terminal.open", size)).kind, "invalid_params");
    const { id } = await call("terminal.open", size);
    await call("terminal.write", { terminal_id: id, data: "exit\r" });
    const write = { terminal_id: id, data: "x" };
    assert.equal(await reason("terminal.write", write), "terminal_exited");
    await call("terminal.close", { terminal_id: id });
    assert.equal(await reason("terminal.write", write), "terminal_not_found");
  });
});
