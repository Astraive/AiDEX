import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { changePanel, currentRoute, go, goBack, leaveSettings, startAt } from "./navigationState";

const thread = { page: "chat", id: "session_A" } as const;

describe("navigating", () => {
  it("starts at the empty thread with the panel closed", () => {
    const state = startAt({ page: "home" });
    assert.deepEqual(currentRoute(state), { page: "chat" });
    assert.equal(state.stack.length, 1);
    assert.equal(state.panel.open, false);
  });

  it("goes back to the place before", () => {
    const state = go(startAt(thread), { page: "history" }, "push");
    assert.deepEqual(currentRoute(state), { page: "history" });
    assert.deepEqual(currentRoute(goBack(state)), thread);
    assert.deepEqual(currentRoute(goBack(goBack(state))), thread);
  });

  it("adds no entry for the place already shown", () => {
    const state = go(startAt({ page: "history" }), { page: "history" }, "push");
    assert.equal(state.stack.length, 1);
  });

  it("opens the panel beside the thread for a link to what is in it", () => {
    const elsewhere = go(startAt({ page: "history" }), { page: "checkpoints", id: "session_A" }, "push");
    assert.deepEqual(currentRoute(elsewhere), { page: "agent", id: "session_A" });
    assert.equal(elsewhere.stack.length, 2);
    assert.deepEqual(elsewhere.panel, { open: true, tab: "changes", expanded: false, asked: true });

    const here = go(startAt(thread), { page: "execution", id: "session_A" }, "push");
    assert.equal(here.stack.length, 1);
    assert.equal(here.panel.tab, "plan");
  });

  it("keeps the panel and its tab while moving between threads, but never over the new one", () => {
    const wide = changePanel(startAt(thread), { open: true, tab: "plan", expanded: true });
    const next = go(wide, { page: "agent", id: "session_B" }, "push");
    assert.deepEqual(next.panel, { open: true, tab: "plan", expanded: false, asked: false });
  });

  it("opens the panel beside the thread again after it was closed at full width", () => {
    const wide = changePanel(startAt(thread), { open: true, expanded: true });
    assert.equal(changePanel(changePanel(wide, { open: false }), { open: true }).panel.expanded, false);
  });
});

describe("leaving the settings", () => {
  it("returns to the place before them, however many sections were opened", () => {
    const inside = [{ page: "settings" }, { page: "models", tab: "local" }, { page: "security" }] as const;
    const state = inside.reduce((from, to) => go(from, to, "push"), startAt(thread));
    assert.deepEqual(leaveSettings(state).stack, [thread]);
  });

  it("falls back to the empty thread, and does nothing outside them", () => {
    assert.deepEqual(currentRoute(leaveSettings(startAt({ page: "security" }))), { page: "chat" });
    const outside = startAt(thread);
    assert.equal(leaveSettings(outside), outside);
  });
});
