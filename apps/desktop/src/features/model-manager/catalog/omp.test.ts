import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { RuntimeDriverInfo, RuntimeHealth } from "@aidex/client/dto/runtime";
import {
  ompAccountText,
  ompCapabilities,
  ompLimitations,
  ompProgramName,
  ompSourceText,
  ompVersionText,
} from "./omp";

const report = (over: Partial<RuntimeHealth> = {}): RuntimeHealth => ({
  id: "omp",
  installed: true,
  protocol_ready: true,
  authenticated: false,
  status: "protocol_ready_auth_unverified",
  limitations: [],
  ...over,
});
const driver: RuntimeDriverInfo = {
  driver: "omp",
  name: "Oh My Pi",
  protocol: "omp_rpc",
  command: [],
  package: null,
  modes: ["agent"],
  permission_modes: ["supervised", "full_access"],
  limitations: ["Subagents stay off."],
  auth_methods: ["vault"],
};

describe("what the screens say about Oh My Pi", () => {
  it("names the one in AiDEX instead of its internal name", () => {
    assert.equal(ompProgramName("bundle:omp"), "The Oh My Pi that comes with AiDEX");
    assert.equal(ompProgramName("tools/omp"), "tools/omp");
  });

  it("says where it came from, also before a check or with an older Core", () => {
    assert.equal(ompSourceText("bundle:omp", null), "Comes with AiDEX");
    assert.equal(ompSourceText("tools/omp", null), "Not checked yet");
    assert.equal(ompSourceText("omp", report({ executable_source: "path" })), "Installed on this computer");
    assert.equal(ompSourceText("tools/omp", report({ executable_source: null })), "Not found");
  });

  it("says whether its version is tested", () => {
    assert.equal(ompVersionText(report()), "Not known yet");
    assert.equal(ompVersionText(report({ version: "18.8.7", compatibility: "tested" })), "18.8.7, tested with AiDEX");
    assert.equal(
      ompVersionText(report({ version: "19.0.0", compatibility: "untested", tested_version: "18.8.7" })),
      "19.0.0, not tested with AiDEX. AiDEX is tested with 18.8.7.",
    );
  });

  it("does not claim a sign-in that was not confirmed", () => {
    const vault = { auth: { kind: "vault", secret_name: "k", env_name: "K" } } as const;
    assert.match(ompAccountText(vault, report()), /Not checked/);
    assert.match(ompAccountText({ auth: { kind: "none" } }, null), /not checked/);
    assert.equal(ompAccountText(vault, report({ authenticated: true })), "Signed in");
  });

  it("lists what it can do and each limitation once", () => {
    assert.deepEqual(ompCapabilities(driver), [
      "Works as an agent inside a project",
      "Permissions: Supervised, Full access",
      "Lists the models it can use",
      "Can use an API key from the drive vault",
    ]);
    assert.deepEqual(ompLimitations(driver, report({ limitations: ["Subagents stay off.", "Slow."] })), [
      "Subagents stay off.",
      "Slow.",
    ]);
  });
});
