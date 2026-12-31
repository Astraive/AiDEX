import assert from "node:assert/strict";
import { test } from "node:test";
import type { RuntimeHealth } from "@aidex/client/dto/runtime";
import { agentNotice } from "./agentNotice";

const report = (status: string, installed: boolean, protocol_ready: boolean) =>
  ({ status, installed, protocol_ready }) as RuntimeHealth;

test("a headline and its detail are separate sentences", () => {
  const summary = { headline: "Not started", detail: "a file of Oh My Pi is damaged", tone: "danger" } as const;
  assert.equal(
    agentNotice(summary, report("integrity_failed", true, false), false),
    "Not started. A file of Oh My Pi is damaged.",
  );
});

test("an agent that does not answer is not called signed out", () => {
  const summary = { headline: "Needs attention", detail: "Installed; sign-in could not be verified.", tone: "warning" } as const;
  const silent = report("installed_auth_unverified", true, false);
  assert.equal(agentNotice(summary, silent, false), "Oh My Pi did not answer the check.");
  assert.equal(agentNotice(summary, silent, true), "AiDEX is offline, so Oh My Pi could not be checked.");
});
