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

  it("does not take a line for the last one when it was written before", () => {
    const line = "| pending |\n";
    const text = new LiveText(false);
    text.save(line.repeat(4), false);
    text.append(line);
    assert.equal(text.whole, line.repeat(4));
    text.append(line);
    // This may be the third and the fourth, or two more.
    assert.equal(text.whole, line.repeat(4));
    text.append("| done |\n");
    assert.equal(text.whole, line.repeat(4));
    text.save(`${line.repeat(4)}| done`, false);
    assert.equal(text.whole, `${line.repeat(4)}| done |\n`);
  });

  it("is not placed by a line that was written before", () => {
    const line = "| pending |\n";
    const text = new LiveText(false);
    text.save(line.repeat(2), false);
    // "| failed |" came in between, and is not known yet.
    text.append(`${line}| done |\n`);
    assert.equal(text.whole, line.repeat(2));
    assert.ok(text.isWaiting);
    text.save(`${line.repeat(2)}| failed |\n${line}| done`, false);
    assert.equal(text.whole, `${line.repeat(2)}| failed |\n${line}| done |\n`);
  });

  it("is only what is saved once all of it is", () => {
    const text = new LiveText(true);
    text.append("One, two, two");
    text.save("One, two", false);
    text.end(true);
    assert.equal(text.whole, "One, two");
  });

  it("keeps the last output of a stopped answer where its place is certain", () => {
    const followed = new LiveText(true);
    followed.append("One, two, three");
    followed.save("One, two", false);
    followed.end(false);
    assert.equal(followed.whole, "One, two, three");

    const found = new LiveText(false);
    found.save("One, two, three", false);
    found.append("two, three, four");
    assert.equal(found.whole, "One, two, three, four");
    found.end(false);
    assert.equal(found.whole, "One, two, three");
  });

  it("goes on right after the saved text when the run was not writing", () => {
    const text = new LiveText(false);
    text.save("Now the tests.", true);
    text.append("They pass.");
    assert.equal(text.whole, "Now the tests.They pass.");
    // What was heard of the saved text before is its end.
    const heard = new LiveText(false);
    heard.append("tests.");
    heard.save("Now the tests.", true);
    heard.append("They pass.");
    assert.equal(heard.whole, "Now the tests.They pass.");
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
