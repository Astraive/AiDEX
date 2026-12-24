import { afterEach, describe, test } from "node:test";
import assert from "node:assert/strict";
import { NAVIGATION_FOCUS_WINDOW_MS, focusFollowsNavigationKey, isNavigationKey, noteKeyPress } from "./focusIntent";

describe("focus intent", () => {
  afterEach(() => noteKeyPress(null));

  test("Tab, arrows, Home/End, Page keys and F6 move focus; Enter, Escape and letters do not", () => {
    const keys = ["Tab", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "End", "PageUp", "PageDown", "F6"];
    for (const key of keys) {
      assert.equal(isNavigationKey(key), true, key);
    }
    for (const key of ["Enter", " ", "Escape", "a", "Shift", "Control"]) {
      assert.equal(isNavigationKey(key), false, key);
    }
  });

  test("focus right after Tab follows navigation", () => {
    noteKeyPress("Tab", 1000);
    assert.equal(focusFollowsNavigationKey(1000), true);
    assert.equal(focusFollowsNavigationKey(1000 + NAVIGATION_FOCUS_WINDOW_MS), true);
  });

  test("focus placed after Enter or Escape (a dialog opening or closing) does not", () => {
    noteKeyPress("Enter", 1000);
    assert.equal(focusFollowsNavigationKey(1016), false);
    noteKeyPress("Escape", 2000);
    assert.equal(focusFollowsNavigationKey(2016), false);
  });

  test("a stale key, a pointer press, or no key at all does not", () => {
    noteKeyPress("Tab", 1000);
    assert.equal(focusFollowsNavigationKey(1001 + NAVIGATION_FOCUS_WINDOW_MS), false);
    noteKeyPress(null);
    assert.equal(focusFollowsNavigationKey(1000), false);
  });
});
