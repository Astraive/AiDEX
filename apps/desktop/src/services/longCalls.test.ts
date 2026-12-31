import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { afterEach, beforeEach, test } from "node:test";
import { call, LONG_RPC_METHODS } from "@aidex/client/rpc";

const scope = globalThis as { window?: unknown };
const originalWindow = scope.window;
let invoked: { command: string; args: unknown }[] = [];

beforeEach(() => {
  invoked = [];
  scope.window = {
    __TAURI_INTERNALS__: {
      invoke: async (command: string, args: unknown) => {
        invoked.push({ command, args });
        return null;
      },
    },
  };
});

afterEach(() => {
  scope.window = originalWindow;
});

test("long inference operations run on a connection of their own", async () => {
  await call("inference.import", { source: "/models/a.gguf" });
  await call("inference.runtime.install", {});
  await call("inference.start", { model_id: "m-1", backend: "auto" });
  await call("inference.catalog");
  await call("inference.model.remove", { id: "m-1" });
  assert.deepEqual(
    invoked.map((entry) => entry.command),
    Array(5).fill("rpc_call_long"),
  );
  assert.deepEqual(invoked[0].args, {
    method: "inference.import",
    params: { source: "/models/a.gguf" },
  });
});

test("starting an MCP server runs on a connection of its own", async () => {
  await call("mcp.start", { id: "files" });
  await call("mcp.restart", { id: "files" });
  await call("mcp.tools", { id: "files" });
  assert.deepEqual(
    invoked.map((entry) => entry.command),
    Array(3).fill("rpc_call_long"),
  );
});

test("an emergency stop never waits behind the call the shared connection is busy with", async () => {
  await call("emergency.stop", { lock_vault: false });
  assert.deepEqual(
    invoked.map((entry) => entry.command),
    ["rpc_call_long"],
  );
});

test("closing a terminal does not hold up what is typed into another", async () => {
  await call("terminal.close", { terminal_id: "term_1" });
  await call("terminal.write", { terminal_id: "term_2", data: "ls\r" });
  assert.deepEqual(
    invoked.map((entry) => entry.command),
    ["rpc_call_long", "rpc_call"],
  );
});

test("following and stopping an operation stays on the shared connection", async () => {
  await call("inference.cancel");
  await call("inference.status");
  await call("inference.stop");
  await call("mcp.list");
  await call("mcp.stop", { id: "files" });
  assert.deepEqual(
    invoked.map((entry) => entry.command),
    Array(5).fill("rpc_call"),
  );
});

test("the bridge accepts exactly the methods sent as long calls", () => {
  const source = readFileSync(
    new URL("../../src-tauri/src/bridge/connection.rs", import.meta.url),
    "utf8",
  );
  const list = /const LONG_CALLS: [^=]*= &\[([\s\S]*?)\n\];/.exec(source)?.[1] ?? "";
  const accepted = [...list.matchAll(/\("([a-z._]+)",/g)].map((match) => match[1]);
  assert.deepEqual(accepted.sort(), [...LONG_RPC_METHODS].sort());
});
