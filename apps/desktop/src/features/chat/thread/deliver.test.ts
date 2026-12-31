import assert from "node:assert/strict";
import { test } from "node:test";
import type { AidexMessage, ChatSession, SentWith } from "@aidex/client/chat";
import { AidexError } from "@aidex/client/errors";
import { arrivedAttachments, deliver, messageToRepeat } from "./deliver";

const question = (text: string, sent: SentWith = {}, truncated = false): AidexMessage => ({
  id: "q",
  role: "user",
  parts: [{ type: "text", text, providerMetadata: { aidex: { index: 0, bytes: 9, truncated } } }],
  metadata: { sent },
});
const answer = { id: "run_1", role: "assistant", parts: [], metadata: { run: { id: "run_1" } } } as unknown as AidexMessage;

test("the message a run answered can be sent again when all of it is known", () => {
  const sent = { skills: ["drive:review"] };
  assert.deepEqual(messageToRepeat([question("Fix it", sent), answer], { id: "run_1" }), { text: "Fix it", sent });
  assert.equal(messageToRepeat([question("Fix i", {}, true), answer], { id: "run_1" }), undefined);
  const attached = { attachments: [{ id: "att_1", name: "a.txt", kind: "text" as const, mime: "text/plain", size: 1 }] };
  assert.equal(messageToRepeat([question("Fix it", attached), answer], { id: "run_1" }), undefined);
  // The question is on a page that was not read yet.
  assert.equal(messageToRepeat([answer], { id: "run_1" }), undefined);
});

test("attachments have arrived once a run answers their message, not when it was only sent", () => {
  const withFile = (id: string) => question("See this", { attachments: [{ id, name: "a.txt", kind: "text", mime: "", size: 1 }] });
  assert.deepEqual([...arrivedAttachments([withFile("att_1"), answer, withFile("att_2")])], ["att_1"]);
});

test("a message is accepted long before its answer ended, and says when it was not sent", async () => {
  let end = () => {};
  const session = (send: ChatSession["send"], unsent?: AidexMessage) =>
    ({ send, state: { unsent }, chat: {} }) as unknown as ChatSession;
  const accepted = session((_, __, onAccepted) => {
    onAccepted?.();
    return new Promise((resolve) => (end = resolve));
  });
  assert.equal(await deliver(accepted, "Hi"), "accepted");
  end();
  assert.equal(await deliver(session(async () => {}, question("Hi")), "Hi"), "unsent");
  await assert.rejects(deliver(session(async () => Promise.reject(new Error("busy"))), "Hi"), /busy/);
});

test("only a message refused because of an emergency stop is taken out of the thread again", async () => {
  const refused = (reason: string) => {
    let isTaken = false;
    const error = new AidexError({ code: "permission_denied", kind: "policy_denied", message: "not now", data: { reason } });
    const takeBack = () => void (isTaken = true);
    const session = { send: async () => {}, state: { unsent: question("Hi") }, chat: { error }, takeBack };
    return { session: session as unknown as ChatSession, isTaken: () => isTaken };
  };
  const stopped = refused("emergency_stop");
  await assert.rejects(deliver(stopped.session, "Hi"), /not now/);
  assert.equal(stopped.isTaken(), true);
  const other = refused("denied_by_rule");
  assert.equal(await deliver(other.session, "Hi"), "unsent");
  assert.equal(other.isTaken(), false);
});
