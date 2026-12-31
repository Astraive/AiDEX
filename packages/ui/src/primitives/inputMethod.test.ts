import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { isInputMethodKey } from "./inputMethod";

describe("keys of an input method", () => {
  it("are those of a composition and the Enter that WebKit sends after it", () => {
    assert.equal(isInputMethodKey({ isComposing: true, keyCode: 13 }), true);
    assert.equal(isInputMethodKey({ isComposing: false, keyCode: 229 }), true);
    assert.equal(isInputMethodKey({ isComposing: false, keyCode: 13 }), false);
  });
});
