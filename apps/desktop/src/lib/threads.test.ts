import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { SessionSummary } from "@aidex/client/dto/sessions";
import { asideLabel, duration, foldedState, groupThreads, heldBecause, shortAge, shownThreads, snoozeChoices, threadState } from "./threads";

const NOW = new Date(2026, 5, 10, 14, 30).getTime(); // a Wednesday
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;

const thread = (id: string, more: Partial<SessionSummary> = {}): SessionSummary => ({
  id,
  status: "idle",
  locked: false,
  updated_at: NOW - HOUR,
  ...more,
});
const ids = (threads: readonly SessionSummary[] | undefined) => threads?.map(({ id }) => id);

describe("what keeps a thread where it is", () => {
  it("holds a thread while its run is under way, and says what ends that", () => {
    assert.equal(heldBecause(thread("idle")), undefined);
    assert.equal(heldBecause(thread("failed", { status: "failed" })), undefined);
    assert.match(heldBecause(thread("works", { status: "running" })) ?? "", /stopped working/);
    assert.match(heldBecause(thread("asks", { status: "waiting_approval" })) ?? "", /answered its request/);
  });

  it("says why the sidebar leaves a thread out", () => {
    assert.equal(asideLabel(thread("here"), NOW), undefined);
    assert.equal(asideLabel(thread("later", { snoozed_until: NOW + HOUR }), NOW), "Snoozed");
    assert.equal(asideLabel(thread("back", { snoozed_until: NOW - HOUR }), NOW), undefined);
    assert.equal(asideLabel(thread("done", { settled_at: NOW - HOUR }), NOW), "Done");
    assert.equal(asideLabel(thread("old", { settled_at: NOW - HOUR, archived_at: NOW }), NOW), "Archived");
  });
});

describe("grouping threads", () => {
  const known = { spaces: [{ id: "spc_1" }], projects: [{ id: "wsp_1" }, { id: "wsp_2" }] };

  it("puts each thread in one place: its space, else its project, else the chats", () => {
    const groups = groupThreads(
      [
        thread("chat"),
        thread("project", { workspace_id: "wsp_1" }),
        thread("both", { workspace_id: "wsp_1", space_id: "spc_1" }),
        thread("orphan", { workspace_id: "wsp_removed", space_id: "spc_removed" }),
      ],
      known,
      NOW,
    );
    assert.deepEqual(ids(groups.spaces.get("spc_1")), ["both"]);
    assert.deepEqual(ids(groups.projects.get("wsp_1")), ["project"]);
    assert.deepEqual(ids(groups.projects.get("wsp_2")), []);
    assert.deepEqual(ids(groups.chats), ["chat", "orphan"]);
  });

  it("lists pinned threads first, then the last active", () => {
    const threads = [
      thread("old", { updated_at: 1 }),
      thread("pinned", { updated_at: 2, pinned: true }),
      thread("new", { updated_at: 3 }),
    ];
    assert.deepEqual(ids(groupThreads(threads, known, NOW).chats), ["pinned", "new", "old"]);
  });

  it("leaves out what was put aside, until a snooze ends", () => {
    const threads = [
      thread("archived", { archived_at: 1 }),
      thread("done", { settled_at: 1 }),
      thread("snoozed", { snoozed_until: NOW + 1 }),
      thread("awake", { snoozed_until: NOW }),
      thread("locked", { locked: true }),
    ];
    assert.deepEqual(ids(groupThreads(threads, known, NOW).chats), ["awake"]);
    assert.deepEqual(ids(groupThreads(threads, known, NOW + 1).chats), ["snoozed", "awake"]);
  });
});

describe("a long list", () => {
  it("is cut, except for the open thread and those that need a look", () => {
    const threads = [
      thread("1"),
      thread("2"),
      thread("open"),
      thread("3"),
      thread("running", { status: "running" }),
      thread("asking", { status: "waiting_approval" }),
      thread("news", { unread: true }),
    ];
    assert.deepEqual(ids(shownThreads(threads, 2, "open")), ["1", "2", "open", "running", "asking", "news"]);
  });
});

describe("a folded project", () => {
  it("says that a thread in it needs the user, before anything else, or that one has news", () => {
    const waits = thread("waits", { status: "waiting_approval" });
    const news = thread("news", { unread: true });
    assert.deepEqual(foldedState([thread("quiet"), news, waits]), { attention: "Needs approval" });
    assert.deepEqual(foldedState([thread("quiet"), news]), { note: "Unread" });
    assert.deepEqual(foldedState([thread("quiet"), thread("works", { status: "running" })]), {});
  });
});

describe("the status of a thread", () => {
  it("says what it is doing or what it needs", () => {
    const label = (status: string, more?: Partial<SessionSummary>) => threadState(thread("a", { status, ...more }), NOW)?.label;
    assert.equal(label("running"), "Working");
    assert.equal(label("pending"), "Working");
    assert.equal(label("waiting_approval"), "Needs approval");
    assert.equal(label("interrupted"), "Paused");
    assert.equal(label("failed"), "Failed");
  });

  it("counts from when the run began", () => {
    assert.equal(threadState(thread("a", { status: "running" }), NOW, NOW - 42_000)?.label, "Working for 42s");
  });

  it("announces a finished run only until it was read, and an idle thread never", () => {
    assert.equal(threadState(thread("a", { status: "completed", unread: true }), NOW)?.label, "Finished");
    assert.equal(threadState(thread("a", { status: "completed" }), NOW), undefined);
    assert.equal(threadState(thread("a", { status: "cancelled" }), NOW), undefined);
    assert.equal(threadState(thread("a", { status: "from_a_newer_core" }), NOW), undefined);
  });
});

describe("times", () => {
  it("words a duration by its largest units", () => {
    assert.deepEqual([0, 59_999, 60_000, HOUR, HOUR + 20 * MINUTE].map(duration), ["0s", "59s", "1m", "1h", "1h 20m"]);
    // The clock of the computer went back.
    assert.equal(duration(-5000), "0s");
  });

  it("gives an age that fits the end of a row", () => {
    const age = (ago: number) => shortAge(NOW - ago, NOW);
    assert.deepEqual([0, 5 * MINUTE, 2 * HOUR, 72 * HOUR].map(age), ["now", "5m", "2h", "3d"]);
    assert.match(age(8 * 24 * HOUR), /2/);
    assert.match(age(400 * 24 * HOUR), /25/);
  });
});

describe("snoozing", () => {
  const until = (day: Date) => snoozeChoices(day.getTime()).map(({ until }) => new Date(until));

  it("wakes later today, tomorrow at nine, or on Monday at nine", () => {
    assert.deepEqual(until(new Date(NOW)), [
      new Date(2026, 5, 10, 17, 30),
      new Date(2026, 5, 11, 9, 0),
      new Date(2026, 5, 15, 9, 0),
    ]);
  });

  it("means the next Monday on a Monday, and offers tomorrow only once on a Sunday", () => {
    assert.deepEqual(until(new Date(2026, 5, 15, 8, 0)).at(-1), new Date(2026, 5, 22, 9, 0));
    assert.deepEqual(until(new Date(2026, 5, 14, 8, 0)).slice(1), [new Date(2026, 5, 15, 9, 0)]);
  });
});
