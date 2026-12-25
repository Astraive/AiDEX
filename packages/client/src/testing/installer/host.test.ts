import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { InstallJob, InstallTarget, SetupErrorPayload } from "../../dto/installer";
import type { InstallerCommands } from "../../methods/installer";
import { createInstallerHost } from "./host";
import type { InstallerOptions } from "./options";

const standard: InstallTarget = { mode: "standard" };
const drive = (letter: string): InstallTarget => ({ mode: "portable", root: `${letter}:\\` });

function open(options?: InstallerOptions) {
  const host = createInstallerHost(options);
  const run = <C extends keyof InstallerCommands>(command: C, args?: InstallerCommands[C]["params"]) =>
    host.invoke(command, args) as Promise<InstallerCommands[C]["result"]>;
  const refusal = (command: keyof InstallerCommands, args?: Record<string, unknown>) =>
    host.invoke(command, args).then(
      () => assert.fail(`${command} was answered`),
      (error: SetupErrorPayload) => error,
    );
  const choose = async () => (await run("choose_package"))?.path ?? assert.fail("no package");
  const start = async (target: InstallTarget) =>
    run("start_install", { target, package: await choose() });
  /** Asks how far the job is until it is over, or until it stays where it is. */
  const follow = async (job: InstallJob): Promise<InstallJob> => {
    for (let last = job; ; ) {
      const next = await run("install_status", { id: job.id });
      if (next.state !== "running" || JSON.stringify(next) === JSON.stringify(last)) return next;
      assert.ok(next.bytes_done >= last.bytes_done && next.bytes_done <= next.bytes_total);
      last = next;
    }
  };
  const plan = async (target: InstallTarget) =>
    run("check_install", { target, package: await choose() });
  return { run, refusal, start, follow, plan };
}

describe("the mock installer host", () => {
  it("installs a package that is found on the next inspection", async () => {
    const { run, start, follow, plan } = open();
    for (const target of [standard, drive("F")]) {
      assert.equal((await run("inspect_target", { target })).installation, null);
      assert.equal((await plan(target)).action, "install");
      const job = await follow(await start(target));
      assert.equal(job.state, "completed");
      const { installation, health } = await run("inspect_target", { target });
      assert.equal(installation?.version, "0.2.0");
      assert.equal(health?.schema_version, health?.current_schema_version);
      assert.equal((await plan(target)).action, "up_to_date");
      await run("launch_installed", { id: job.id });
    }
  });

  it("keeps the version before an upgrade, and refuses to go back", async () => {
    const { run, start, follow } = open();
    const { report } = await follow(await start(drive("E")));
    assert.deepEqual([report?.action, report?.previous], ["upgrade", "0.1.0"]);
    const { installation } = await run("inspect_target", { target: drive("E") });
    assert.deepEqual([installation?.version, installation?.previous], ["0.2.0", "0.1.0"]);

    const newer = await open({ installed: "0.3.0" }).plan(drive("E"));
    assert.deepEqual([newer.action, newer.problems[0].error.kind], [null, "not_newer"]);
  });

  it("refuses the system disk, drives that are gone, and full ones", async () => {
    const { run, refusal, plan } = open();
    assert.equal((await run("inspect_target", { target: drive("C") })).eligible, false);
    assert.equal((await refusal("inspect_target", { target: drive("Z") })).kind, "drive_removed");
    const [problem] = (await plan(drive("G"))).problems;
    assert.equal(problem.error.kind, "low_space");
    assert.ok(Number(problem.error.data.required_bytes) > Number(problem.error.data.available_bytes));
    const path = (await run("choose_package"))?.path;
    const started = await refusal("start_install", { target: drive("G"), package: path });
    assert.equal(started.kind, "low_space");
  });

  it("counts what an interrupted install left as free, and forgets it once it is gone", async () => {
    const { run, start, follow, plan } = open();
    const { free_bytes, package: details, problems } = await plan(drive("H"));
    const raw = async () => (await run("inspect_target", { target: drive("H") })).volume.free_bytes;
    assert.ok(Number(await raw()) < Number(details?.required_bytes));
    assert.ok(Number(free_bytes) > Number(details?.required_bytes));
    assert.deepEqual(problems, []);
    assert.equal((await follow(await start(drive("H")))).state, "completed");
    assert.equal(await raw(), free_bytes);
    assert.equal((await plan(drive("H"))).free_bytes, free_bytes);
  });

  it("checks the version that is there without room for another copy", async () => {
    const full: InstallerOptions = { installed: "0.2.0", full: true };
    const { start, follow, plan } = open(full);
    const { action, free_bytes, package: details, problems } = await plan(drive("E"));
    assert.equal(action, "up_to_date");
    assert.ok(Number(free_bytes) < Number(details?.required_bytes));
    assert.deepEqual(problems, []);
    const job = await follow(await start(drive("E")));
    assert.deepEqual([job.state, job.phase, job.report?.action], ["completed", "check", "up_to_date"]);
    assert.equal(job.damaged, false);

    const damaged = open({ ...full, job: "low_space" });
    const failed = await damaged.follow(await damaged.start(drive("E")));
    assert.equal(failed.error?.required_bytes, details?.required_bytes);
    assert.equal(failed.error?.available_bytes, free_bytes);
    assert.equal(failed.damaged, true);
    const [problem] = (await open({ full: true }).plan(drive("E"))).problems;
    assert.equal(problem.error.kind, "low_space");
  });

  it("does not replace an intact version with another build of it", async () => {
    const { run, follow, plan } = open({ installed: "0.2.0", package: "rebuilt" });
    assert.equal((await plan(drive("E"))).other_build, false);
    const path = (await run("find_package"))?.path ?? assert.fail("no package");
    const target = drive("E");
    assert.equal((await run("check_install", { target, package: path })).other_build, true);
    const job = await follow(await run("start_install", { target, package: path }));
    assert.deepEqual([job.state, job.error?.code], ["failed", "not_newer"]);
  });

  it("covers a computer without drives, one that cannot be read, and read-only targets", async () => {
    assert.deepEqual(await open({ scenario: "empty" }).run("list_drives"), []);
    assert.equal((await open({ scenario: "errors" }).refusal("list_drives")).code, "internal");
    const [problem] = (await open({ scenario: "read-only" }).plan(drive("F"))).problems;
    assert.equal(problem.error.kind, "read_only");
  });

  it("covers packages that are refused or missing", async () => {
    const kind = async (option: InstallerOptions["package"]) =>
      (await open({ package: option }).run("find_package"))?.error?.kind;
    assert.equal(await kind("signed"), undefined);
    assert.equal(await kind("unsigned"), "not_signed");
    assert.equal(await kind("foreign"), "incompatible");
    assert.equal(await open({ package: "none" }).run("find_package"), null);
  });

  it("cancels an install until its version is activated", async () => {
    const waiting = open({ job: "waits" });
    const job = await waiting.follow(await waiting.start(drive("E")));
    assert.equal(job.state, "running");
    assert.equal((await waiting.run("current_install"))?.id, job.id);
    assert.equal(await waiting.run("cancel_install", { id: job.id }), true);
    assert.equal((await waiting.follow(job)).state, "cancelled");
    assert.equal(await waiting.run("current_install"), null);
    const { installation } = await waiting.run("inspect_target", { target: drive("E") });
    assert.equal(installation?.version, "0.1.0");

    const late = open({ job: "activates" });
    const last = await late.follow(await late.start(drive("E")));
    assert.equal(last.phase, "activate");
    assert.equal(await late.run("cancel_install", { id: last.id }), false);
  });

  it("fails an install in the middle, and AiDEX when it is opened", async () => {
    const removed = open({ job: "drive_removed" });
    const job = await removed.follow(await removed.start(drive("F")));
    assert.deepEqual([job.state, job.error?.code], ["failed", "drive_removed"]);
    const inspect = { target: drive("F") };
    assert.equal((await removed.refusal("inspect_target", inspect)).kind, "drive_removed");
    assert.equal((await removed.run("inspect_target", inspect)).installation, null);
    assert.equal((await removed.refusal("launch_installed", { id: job.id })).kind, "not_installed");

    const broken = open({ launches: false });
    const { id } = await broken.follow(await broken.start(drive("F")));
    assert.equal((await broken.refusal("launch_installed", { id })).kind, "launch_failed");
  });
});
