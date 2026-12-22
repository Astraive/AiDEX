import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { BridgeErrorPayload } from "../../errors";
import type { InstallerCommands } from "../../methods/installer";
import { createInstallerHost } from "./index";
import type { InstallerScenario } from "./options";

function open(scenario?: InstallerScenario) {
  const host = createInstallerHost({ scenario });
  const run = <C extends keyof InstallerCommands>(command: C, args?: InstallerCommands[C]["params"]) =>
    host.invoke(command, args) as Promise<InstallerCommands[C]["result"]>;
  const refusal = (command: keyof InstallerCommands, args?: Record<string, unknown>) =>
    host.invoke(command, args).then(
      () => assert.fail(`${command} was answered`),
      (error: BridgeErrorPayload) => error,
    );
  return { host, run, refusal };
}

describe("the mock installer host", () => {
  it("prepares a target that then inspects as an AiDEX target", async () => {
    const { run } = open();
    assert.equal((await run("inspect_normal_target")).health, null);
    const report = await run("init_normal_target");
    assert.equal(report.previous_schema_version, null);
    assert.ok(report.directories.includes("private/vault"));
    const { health, volume } = await run("inspect_normal_target");
    assert.equal(health?.schema_version, health?.current_schema_version);
    assert.equal(volume.has_aidex_manifest, true);
  });

  it("refuses the system disk and drives that are not there", async () => {
    const { run, refusal } = open();
    assert.equal((await run("inspect_drive", { root: "C:\\" })).eligible, false);
    assert.equal((await refusal("init_drive", { root: "C:\\" })).kind, "not_eligible");
    assert.equal((await refusal("inspect_drive", { root: "Z:\\" })).code, "not_found");
  });

  it("covers a computer without drives, one that cannot be read, and read-only targets", async () => {
    assert.deepEqual(await open("empty").run("list_drives"), []);
    assert.equal((await open("errors").refusal("list_drives")).code, "internal");
    const readOnly = open("read-only");
    assert.equal((await readOnly.run("inspect_drive", { root: "F:\\" })).eligible, true);
    assert.equal((await readOnly.refusal("init_drive", { root: "F:\\" })).kind, "read_only");
  });
});
