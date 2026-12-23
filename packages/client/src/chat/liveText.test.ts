import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { LiveText } from "./liveText";

describe("the text of an answer", () => {
  it("is what arrived, whichever of the two copies is ahead", () => {
    const text = new LiveText(true);
    text.append("The race is ");
    text.save("The race", false);
    assert.equal(text.whole, "The race is ");
    text.save("The race is in", false);
    text.append("in the middleware");
    assert.equal(text.whole, "The race is in the middleware");
  });

  it("goes on where it was followed again, without saying anything twice", () => {
    const text = new LiveText(false);
    text.save("Both tabs refresh at the s", false);
    text.append("sh at the same ");
    text.append("time.");
    assert.equal(text.whole, "Both tabs refresh at the same time.");
  });

  it("leaves out output it cannot place until the text in between is saved", () => {
    const text = new LiveText(false);
    text.save("Both tabs", false);
    text.append("the same time.");
    assert.equal(text.whole, "Both tabs");
    assert.equal(text.isWaiting, true);
    text.save("Both tabs refresh at the same ti", false);
    assert.equal(text.whole, "Both tabs refresh at the same time.");
    assert.equal(text.isWaiting, false);
  });

  it("does not guess between repeated characters", () => {
    const text = new LiveText(false);
    text.save("| --- | --- | --- | ---", false);
    text.append("--- | --- | --- | end");
    assert.equal(text.whole, "| --- | --- | --- | ---");
    text.save("| --- | --- | --- | --- | --- | en", false);
    assert.equal(text.whole, "| --- | --- | --- | --- | --- | end");
  });

  it("goes on right after the saved text when the run was not writing", () => {
    const text = new LiveText(false);
    text.save("Now the tests.", true);
    text.append("They pass.");
    assert.equal(text.whole, "Now the tests.They pass.");
  });

  it("takes the saved text when output was lost or came twice", () => {
    const text = new LiveText(true);
    text.append("One, ");
    text.append("two, ");
    text.append("two, ");
    text.save("One, two, three", false);
    assert.equal(text.whole, "One, two, three");
    text.append(", four, five");
    assert.equal(text.whole, "One, two, three");
    text.save("One, two, three, four, f", false);
    assert.equal(text.whole, "One, two, three, four, five");
  });
});
