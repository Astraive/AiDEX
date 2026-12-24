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

  it("leaves out what was written before the run stopped to wait, and only comes late", () => {
    const text = new LiveText(false);
    text.save("Now the tests.", true);
    text.append("the ");
    // It is read again before the rest of it comes.
    text.save("Now the tests.", true);
    text.append("tests.");
    assert.equal(text.whole, "Now the tests.");
    text.settle();
    text.append("They pass.");
    assert.equal(text.whole, "Now the tests.They pass.");
    text.end(false);
    assert.equal(text.whole, "Now the tests.They pass.");

    const stopped = new LiveText(false);
    stopped.save("Now the tests.", true);
    stopped.append("tests.");
    stopped.end(false);
    assert.equal(stopped.whole, "Now the tests.");
  });

  it("leaves out each stretch that comes late, and what comes after them is new", () => {
    const saved = "First I look. Now I run it.";
    for (const ends of [true, false]) {
      const text = new LiveText(false);
      text.save(saved, true);
      for (const stretch of [["First ", "I look. "], ["Now I run ", "it."]]) {
        for (const output of stretch) text.append(output);
        text.settle();
      }
      assert.equal(text.whole, saved);
      // All of the saved text came, so not even the same words are late any more.
      if (ends) text.append("Now I run it.");
      else text.append("First ");
      assert.equal(text.whole, `${saved}${ends ? "Now I run it." : "First "}`);
      text.end(false);
      assert.equal(text.whole, `${saved}${ends ? "Now I run it." : "First "}`);
    }

    // Followed from the middle of the first stretch on, with the second one still on its way.
    const joined = new LiveText(false);
    joined.save(saved, true);
    joined.append("look. ");
    joined.settle();
    joined.append("Now I ");
    joined.end(false);
    assert.equal(joined.whole, saved);
  });

  it("takes nothing for late after output was lost", () => {
    const text = new LiveText(false);
    text.save("Now the tests.", true);
    text.interrupt();
    text.append("Now the ");
    // Whatever was written before this has to be saved first.
    assert.equal(text.whole, "Now the tests.");
    assert.equal(text.isWaiting, true);
  });

  it("holds nothing back once the run goes on", () => {
    const text = new LiveText(false);
    text.save("Done. Now the tests.", true);
    text.append("tests.");
    text.goOn();
    text.append("Done.");
    assert.equal(text.whole, "Done. Now the tests.Done.");
    text.end(false);
    assert.equal(text.whole, "Done. Now the tests.Done.");
  });

  it("shows new output that starts like something saved as soon as it differs", () => {
    const text = new LiveText(false);
    text.save("The tests run.", true);
    text.append("The");
    assert.equal(text.whole, "The tests run.");
    text.append(" tests pass.");
    assert.equal(text.whole, "The tests run.The tests pass.");
    text.append("The");
    assert.equal(text.whole, "The tests run.The tests pass.The");

    // Or as soon as it is saved, or the start of it.
    for (const again of ["Done.", "Do", "Done. Now"]) {
      const saved = new LiveText(false);
      saved.save("Done. Now the tests.", true);
      saved.append("Done.");
      saved.save(`Done. Now the tests.${again}`, false);
      saved.settle();
      saved.append(" Now");
      assert.equal(saved.whole, "Done. Now the tests.Done. Now");
      saved.append(" all pass.");
      assert.equal(saved.whole, "Done. Now the tests.Done. Now all pass.");
    }
  });

  it("goes on after a line the run said again", () => {
    for (const heard of ["", "check."]) {
      const text = new LiveText(false);
      text.append(heard);
      text.save("Let me check.", true);
      text.append("Let me check.");
      // This is the last line or a new one, until it is saved.
      text.settle();
      assert.equal(text.whole, "Let me check.");
      text.save("Let me check.Let me check.", true);
      text.append("All tests pass.");
      assert.equal(text.whole, "Let me check.Let me check.All tests pass.");
      text.end(false);
      assert.equal(text.whole, "Let me check.Let me check.All tests pass.");
    }

    const late = new LiveText(false);
    late.save("Let me check.", true);
    late.append("Let me check.");
    late.settle();
    late.append("Let me check.");
    late.save("Let me check.Let me check.", true);
    late.append("All tests pass.");
    assert.equal(late.whole, "Let me check.Let me check.All tests pass.");
  });

  it("keeps the place of what comes after output that was held back", () => {
    const text = new LiveText(false);
    text.save("Done. Now the tests.", true);
    const before = text.here();
    assert.ok(text.isHere(before));
    text.append("Done.");
    assert.ok(!text.isHere(before));
    const late = text.here();
    assert.ok(text.isHere(late));
    assert.equal(text.positionOf(late), "Done. Now the tests.".length);
    text.append(" Now they pass.");
    const place = text.here();
    text.append("Done.");
    assert.ok(!text.isHere(place));
    assert.equal(text.positionOf(place), "Done. Now the tests. Now they pass.".length);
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
