import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { bytesOf } from "./nativeView";
import { open } from "./openHost";
import { WRONG_PASSPHRASE } from "./vault";

describe("the mock desktop host", () => {
  it("answers the way the daemon does while the vault is locked", async () => {
    const { call, refusal } = open("locked");
    const { sessions } = await call("conversation.list");
    assert.ok(sessions.length > 0);
    assert.ok(sessions.every(({ locked, title }) => locked && title === undefined));
    assert.equal((await refusal("settings.get")).kind, "vault_locked");
    assert.equal((await refusal("conversation.get", { id: "session_CHAT" })).kind, "vault_locked");
    assert.equal((await refusal("runtime.list")).kind, "vault_locked");
    assert.equal((await call("workspace.list")).workspaces.length, 5);
    assert.ok((await call("model.list")).models.length > 0);
  });

  it("opens the vault with any passphrase but the wrong one", async () => {
    const { call, refusal } = open("locked");
    const wrong = await refusal("vault.unlock", { passphrase: WRONG_PASSPHRASE });
    assert.deepEqual(wrong.data, { reason: "wrong_passphrase" });
    assert.equal((await call("vault.unlock", { passphrase: "anything else" })).state, "unlocked");
    assert.equal((await call("settings.get")).theme, "dark");
  });

  it("refuses the files of a missing project and the Git state of a plain folder", async () => {
    const { call, refusal } = open();
    const missing = { workspace_id: "wsp_01OLD" };
    assert.equal((await call("workspace.get", { id: "wsp_01OLD" })).repository, null);
    assert.equal((await refusal("workspace.files.tree", missing)).kind, "unavailable");
    assert.equal((await refusal("workspace.git.log", missing)).kind, "unavailable");
    const folder = { workspace_id: "wsp_01NOTES" };
    assert.ok((await call("workspace.files.tree", folder)).entries.length > 0);
    assert.equal((await refusal("workspace.git.status", folder)).kind, "conflict");
    assert.equal((await refusal("workspace.files.read", { path: "none.ts" })).kind, "not_found");
    assert.ok((await call("workspace.git.status", {})).entries.length > 0);
  });

  it("opens every folder it lists and reads every file in them, at one size", async () => {
    const { call, refusal } = open();
    const files: string[] = [];
    const folders: (string | undefined)[] = [undefined];
    for (const folder of folders)
      for (const { path, kind, size } of (await call("workspace.files.tree", { path: folder }))
        .entries) {
        if (kind === "directory") {
          folders.push(path);
          continue;
        }
        files.push(path);
        const { content, size: read } = await call("workspace.files.read", { path });
        assert.deepEqual([size, read], [bytesOf(content ?? ""), size], path);
      }
    assert.ok(folders.includes("src/lib"));
    assert.ok(files.includes("src/lib/token.ts"));
    assert.equal((await refusal("workspace.files.tree", { path: "none" })).kind, "invalid_params");

    const { messages, checkpoints } = await call("conversation.get", { id: "session_AGENT" });
    const results = messages
      .filter(({ tool_call_id }) => tool_call_id === "a1" || tool_call_id === "a2")
      .map(({ content }) => JSON.parse(content).content);
    const [{ entries: listed }, { path, size, content }] = results;
    const entry = listed.find((candidate: { path: string }) => candidate.path === path);
    assert.deepEqual([entry.size, size], [bytesOf(content), bytesOf(content)]);
    assert.equal(checkpoints[0].before_bytes, size);
  });

  it("finds a line where the file has it, and reads on from there", async () => {
    const { call } = open();
    const [match] = (await call("workspace.files.search", { pattern: "refresh" })).matches;
    const page = { path: match.path, start_line: match.line, max_lines: 1 };
    const read = await call("workspace.files.read", page);
    assert.equal(read.content, `${match.text}\n`);
    assert.deepEqual([read.end_line, read.next_line], [match.line, match.line + 1]);
    const rest = await call("workspace.files.read", { path: match.path, start_line: match.line + 1 });
    assert.deepEqual([rest.truncated, rest.next_line], [false, null]);
  });

  it("starts without a vault in setup and creates one", async () => {
    const { call, refusal } = open("setup");
    assert.deepEqual(await call("vault.status"), { state: "missing" });
    assert.deepEqual((await refusal("settings.get")).data, { reason: "vault_not_found" });
    assert.ok((await call("vault.init", { passphrase: "12345678", recovery: true })).recovery_key);
    assert.deepEqual((await call("conversation.list")).sessions, []);
    assert.equal((await call("settings.get")).model_id, "");
  });

  it("refuses every daemon method without a drive or a running daemon", async () => {
    assert.equal((await open("no-drive").refusal("workspace.list")).kind, "no_drive");
    assert.equal((await open("stopped").refusal("workspace.list")).kind, "daemon_unavailable");
    const status = await open("no-drive").host.invoke("aidex_status");
    assert.deepEqual(status, {
      app_version: "0.1.0",
      drive: { state: "none" },
      daemon: { state: "no_drive" },
    });
  });

  it("fails reads of records in errors, but not preferences", async () => {
    const { call, refusal } = open("errors");
    assert.equal((await refusal("conversation.list")).kind, "internal");
    assert.equal((await refusal("workspace.get", { id: "wsp_01AIDEX" })).kind, "internal");
    assert.equal((await call("settings.get")).theme, "dark");
  });

  it("publishes a lock to the page's stream", async () => {
    const { host, call, refusal, events } = open();
    await host.invoke("rpc_subscribe", {
      method: "events.subscribe",
      params: { after: 0, filter: { kinds: ["vault.locked"] } },
    });
    host.lockVault();
    assert.deepEqual(
      events.map(({ type }) => type),
      ["vault.locked"],
    );
    assert.equal((await call("vault.status")).state, "locked");
    assert.equal((await refusal("conversation.get", { id: "session_CHAT" })).kind, "vault_locked");
  });

  it("streams the private details of a run only while the vault is unlocked", async () => {
    const { host, call, events, follow } = open();
    await follow("session_AGENT");
    const scope = { session_id: "session_AGENT" };
    const thinking = (text: string) =>
      host.emit({ type: "agent.thinking_delta", data: { agent_id: "run_AGENT", text } }, scope);
    thinking("first");
    host.lockVault();
    thinking("while locked");
    await call("vault.unlock", { passphrase: "anything else" });
    thinking("last");
    assert.deepEqual(
      events.map(({ data }) => data?.text),
      ["first", "last"],
    );
    const { events: stored } = await call("events.replay", {});
    assert.ok(stored.every(({ event }) => event.type !== "agent.thinking_delta"));
  });

  it("lists approvals oldest first, and the newest unless a page is asked for", async () => {
    const { call } = open();
    const all = await call("approval.list");
    assert.deepEqual(
      all.approvals.map(({ run_id }) => run_id),
      ["run_APPROVAL", "run_COMMAND"],
    );
    assert.equal(all.truncated, false);
    const newest = await call("approval.list", { limit: 1 });
    assert.deepEqual(newest.approvals, all.approvals.slice(-1));
    assert.equal(newest.truncated, true);
    const oldest = await call("approval.list", { limit: 1, offset: 0 });
    assert.deepEqual(oldest.approvals, all.approvals.slice(0, 1));
    assert.equal(oldest.next_offset, 1);
  });

  it("lets a test answer for a method", async () => {
    const { host, call } = open("errors");
    host.respond("workspace.list", { workspaces: [], selected: null });
    assert.deepEqual(await call("workspace.list"), { workspaces: [], selected: null });
  });

  it("fails a method for as many calls as a test asks, from the call it names", async () => {
    const { host, call, refusal } = open();
    host.fail("workspace.list", { answered: 1, times: 2 });
    await call("workspace.list");
    assert.equal((await refusal("workspace.list")).kind, "internal");
    assert.equal((await refusal("workspace.list")).kind, "internal");
    await call("workspace.list");
    host.fail("workspace.list", { times: 9 });
    assert.equal((await refusal("workspace.list")).kind, "internal");
    host.fail("workspace.list", { times: 0 });
    await call("workspace.list");
  });

  it("reports a method it does not know, and counts what is unanswered", async () => {
    const reported: unknown[] = [];
    const { error } = console;
    console.error = (text: unknown) => reported.push(text);
    const { host, refusal } = open();
    const answer = refusal("mcp.import");
    assert.equal(host.pending(), 1);
    assert.equal((await answer).kind, "method_not_found");
    console.error = error;
    assert.equal(host.pending(), 0);
    assert.deepEqual(reported, ["[mock host] no answer for mcp.import"]);
    assert.deepEqual(host.calls, ["mcp.import"]);
  });

  it("never shares its records with the page", async () => {
    const { call } = open();
    (await call("workspace.list")).workspaces.length = 0;
    assert.equal((await call("workspace.list")).workspaces.length, 5);
  });
});
