import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { KeybindingRule } from "@aidex/client/dto/preferences";
import { chordFromEvent, formatKeyChord, parseKeyChord, type KeyEventLike } from "./keyChord";
import {
  chordOf,
  chordProblem,
  commandFor,
  conflictsOf,
  effectiveBindings,
  isPrintKey,
  withoutRules,
  withRule,
  type KeyContext,
} from "./keybindings";
import { keyCommands } from "./shortcuts";

const press = (key: string, held: Partial<KeyEventLike> = {}): KeyEventLike => ({
  key,
  code: /^[a-z]$/i.test(key) ? `Key${key.toUpperCase()}` : "",
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  shiftKey: false,
  ...held,
});
const ctrl = (key: string, held: Partial<KeyEventLike> = {}) => press(key, { ctrlKey: true, ...held });

const anywhere: KeyContext = { inThread: false, textFocus: false };
const thread: KeyContext = { inThread: true, textFocus: false };

/** What the mock drive and every real one have saved without the user choosing anything. */
const shipped = { new_session: "Mod+k", search: "Mod+p", toggle_sidebar: "Mod+b", providers: "Mod+Shift+p" };
const bindings = (rules: KeybindingRule[] = [], shortcuts: Record<string, string> = shipped, apple = false) =>
  effectiveBindings(rules, shortcuts, apple);

describe("the default keys", () => {
  it("open the palette with Mod+K and start a thread with Mod+N, whatever was shipped before", () => {
    assert.equal(commandFor(ctrl("k"), bindings(), anywhere, false), "search");
    assert.equal(commandFor(ctrl("n"), bindings(), anywhere, false), "new-thread");
    assert.equal(commandFor(ctrl("p"), bindings(), anywhere, false), undefined);
  });

  it("keep a chord the user had saved in the older preference", () => {
    const own = bindings([], { ...shipped, new_session: "Mod+j" });
    assert.equal(commandFor(ctrl("j"), own, anywhere, false), "new-thread");
    assert.equal(commandFor(ctrl("n"), own, anywhere, false), undefined);
  });

  it("use ⌘ on Apple platforms and Ctrl elsewhere", () => {
    const meta = press("k", { metaKey: true });
    assert.equal(commandFor(meta, bindings([], shipped, true), anywhere, true), "search");
    assert.equal(commandFor(ctrl("k"), bindings([], shipped, true), anywhere, true), undefined);
    assert.equal(commandFor(meta, bindings(), anywhere, false), undefined);
  });

  it("apply where they say", () => {
    const panel = ctrl("b", { altKey: true });
    assert.equal(commandFor(panel, bindings(), thread, false), "panel");
    assert.equal(commandFor(panel, bindings(), anywhere, false), undefined);
  });

  it("are all usable chords", () => {
    for (const { defaultKey } of keyCommands)
      for (const apple of [true, false]) if (defaultKey) assert.equal(chordProblem(defaultKey, apple), null, defaultKey);
  });
});

describe("the user's rules", () => {
  it("replace the command's default key", () => {
    const own = bindings(withRule([], "new-thread", "Mod+Shift+o"));
    assert.equal(commandFor(ctrl("o", { shiftKey: true }), own, anywhere, false), "new-thread");
    assert.equal(commandFor(ctrl("n"), own, anywhere, false), undefined);
    assert.equal(chordOf("new-thread", own, false), "Mod+Shift+o");
  });

  it("leave a command without a key when the key is empty, and give it back on reset", () => {
    const removed = withRule([], "search", "");
    assert.equal(commandFor(ctrl("k"), bindings(removed), anywhere, false), undefined);
    assert.equal(chordOf("search", bindings(removed), false), undefined);
    assert.equal(commandFor(ctrl("k"), bindings(withoutRules(removed, "search")), anywhere, false), "search");
  });

  it("win over the defaults, and the last one over those before it", () => {
    const one = bindings([{ key: "Mod+k", command: "projects" }]);
    assert.equal(commandFor(ctrl("k"), one, anywhere, false), "projects");
    const two = bindings([
      { key: "Mod+k", command: "projects" },
      { key: "Mod+k", command: "plugins", when: "in_thread" },
    ]);
    assert.equal(commandFor(ctrl("k"), two, thread, false), "plugins");
    assert.equal(commandFor(ctrl("k"), two, anywhere, false), "projects");
  });

  it("can hold only while typing, or only while not", () => {
    const own = bindings([{ key: "Alt+n", command: "new-thread", when: "not_text_focus" }]);
    const alt = press("n", { altKey: true });
    assert.equal(commandFor(alt, own, anywhere, false), "new-thread");
    assert.equal(commandFor(alt, own, { inThread: false, textFocus: true }, false), undefined);
  });

  it("do nothing for a command that has no keys, or for a chord that typing would run", () => {
    const own = bindings([
      { key: "Mod+u", command: "approve-all" },
      { key: "y", command: "new-thread" },
      { key: "Shift+y", command: "plugins" },
      { key: "Mod+v", command: "settings" },
    ]);
    for (const event of [ctrl("u"), press("y"), press("Y", { shiftKey: true }), ctrl("v")])
      assert.equal(commandFor(event, own, anywhere, false), undefined);
  });
});

describe("conflicts", () => {
  const conflictsFor = (rules: KeybindingRule[], command: string, apple = false) => {
    const all = bindings(rules, shipped, apple);
    const mine = all.find((binding) => binding.command === command)!;
    return conflictsOf(mine, all, apple).map(({ other, wins }) => [other.command, wins]);
  };

  it("name the other command on the key, and which of the two wins", () => {
    const rules = [{ key: "Mod+n", command: "projects" }];
    assert.deepEqual(conflictsFor(rules, "new-thread"), [["projects", true]]);
    assert.deepEqual(conflictsFor(rules, "projects"), [["new-thread", false]]);
  });

  it("are chords that the same press matches on this platform", () => {
    const rules = [{ key: "Ctrl+n", command: "projects" }];
    assert.equal(conflictsFor(rules, "new-thread").length, 1);
    assert.equal(conflictsFor(rules, "new-thread", true).length, 0);
  });

  it("are not two keys that never apply together", () => {
    assert.deepEqual(
      conflictsFor(
        [
          { key: "Mod+j", command: "projects", when: "in_thread" },
          { key: "Mod+j", command: "plugins", when: "not_in_thread" },
        ],
        "projects",
      ),
      [],
    );
  });

  it("hide the label of a key that another command took", () => {
    const all = bindings([{ key: "Mod+n", command: "projects" }]);
    assert.equal(chordOf("new-thread", all, false), undefined);
    assert.equal(chordOf("projects", all, false), "Mod+n");
  });
});

describe("recording a key", () => {
  it("writes the platform's command modifier as Mod", () => {
    assert.equal(chordFromEvent(ctrl("j", { shiftKey: true }), false), "Mod+Shift+j");
    assert.equal(chordFromEvent(press("j", { metaKey: true }), true), "Mod+j");
    assert.equal(chordFromEvent(ctrl("j"), true), "Ctrl+j");
    assert.equal(chordFromEvent(press("j", { metaKey: true }), false), "Meta+j");
  });

  it("names the key that was pressed, not what Alt or Shift typed with it", () => {
    assert.equal(chordFromEvent(press("∆", { altKey: true, metaKey: true, code: "KeyJ" }), true), "Mod+Alt+j");
    assert.equal(chordFromEvent(ctrl("!", { shiftKey: true, code: "Digit1" }), false), "Mod+Shift+1");
    assert.equal(chordFromEvent(ctrl(" "), false), "Mod+space");
    assert.ok(parseKeyChord("Mod+space"));
  });

  it("is nothing while only modifiers are held", () => {
    assert.equal(chordFromEvent(ctrl("Control"), false), null);
    assert.equal(chordFromEvent(press("AltGraph", { altKey: true }), false), null);
  });

  it("refuses keys that type, move around, edit text or zoom", () => {
    for (const chord of ["a", "Shift+a", "Mod+Enter", "Alt+Tab", "Mod+Escape", "Mod+c", "Mod+-", "Mod++", ""])
      assert.notEqual(chordProblem(chord, false), null, chord);
    for (const apple of [true, false])
      for (const chord of ["Mod+_", "Mod+Shift+_", "Mod+Shift+-", "Mod+Shift+=", "Mod+0", "Mod+Shift+0"])
        assert.match(chordProblem(chord, apple) ?? "", /zoom/, chord);
    for (const chord of ["F2", "Alt+a", "Mod+space", "Mod+Shift+k"]) assert.equal(chordProblem(chord, false), null, chord);
  });
});

describe("layouts that place letters elsewhere than a US keyboard", () => {
  const layouts = [
    { name: "AZERTY", typed: "a", code: "KeyQ" },
    { name: "AZERTY", typed: "q", code: "KeyA" },
    { name: "QWERTZ", typed: "z", code: "KeyY" },
    { name: "QWERTZ", typed: "y", code: "KeyZ" },
    { name: "Dvorak", typed: "k", code: "KeyV" },
  ];

  it("record the letter the layout typed, also with Shift or Alt", () => {
    for (const { name, typed, code } of layouts) {
      const shifted = ctrl(typed.toUpperCase(), { code, shiftKey: true });
      assert.equal(chordFromEvent(shifted, false), `Mod+Shift+${typed}`, name);
      assert.equal(chordFromEvent(press(typed, { code, altKey: true }), false), `Alt+${typed}`, name);
    }
    // Redo is refused wherever the layout has its Z.
    assert.notEqual(chordProblem(chordFromEvent(ctrl("Z", { code: "KeyY", shiftKey: true }), false)!, false), null);
  });

  it("run only the command of the letter typed", () => {
    const own = bindings([
      { key: "Mod+Shift+a", command: "projects" },
      { key: "Mod+Shift+q", command: "plugins" },
    ]);
    assert.equal(commandFor(ctrl("A", { code: "KeyQ", shiftKey: true }), own, anywhere, false), "projects");
    assert.equal(commandFor(ctrl("Q", { code: "KeyA", shiftKey: true }), own, anywhere, false), "plugins");
  });

  it("keep punctuation on a letter key and a zoom character on a digit key", () => {
    assert.equal(chordFromEvent(ctrl(",", { code: "KeyM" }), false), "Mod+,");
    assert.equal(chordFromEvent(ctrl("-", { code: "Digit6" }), false), "Mod+-");
    assert.equal(chordFromEvent(ctrl("&", { code: "Digit1" }), false), "Mod+1");
  });

  it("go by the physical key where no Latin letter was typed", () => {
    assert.equal(chordFromEvent(ctrl("л", { code: "KeyK" }), false), "Mod+k");
    assert.equal(commandFor(ctrl("л", { code: "KeyK" }), bindings(), anywhere, false), "search");
    assert.equal(chordFromEvent(press("Dead", { altKey: true, code: "KeyE" }), true), "Alt+e");
  });
});

describe("keys that are needed while typing", () => {
  const word = ["arrowleft", "arrowright", "arrowup", "arrowdown", "home", "end"];
  const everywhere = [
    ...["c", "v", "x", "a", "z", "y", "insert"].map((key) => `Mod+${key}`),
    "Mod+Shift+z",
    "Mod+Shift+v",
    ...word.flatMap((key) => [`Mod+${key}`, `Mod+Shift+${key}`]),
  ];
  const onApple = [...word.flatMap((key) => [`Alt+${key}`, `Alt+Shift+${key}`]), "Mod+Alt+Shift+v"];

  it("are each refused", () => {
    for (const chord of everywhere)
      for (const apple of [true, false]) assert.match(chordProblem(chord, apple) ?? "", /editing|zoom/, chord);
    for (const chord of onApple) assert.match(chordProblem(chord, true) ?? "", /editing/, chord);
  });

  it("are refused when recorded", () => {
    assert.ok(chordProblem(chordFromEvent(ctrl("ArrowLeft"), false)!, false));
    assert.ok(chordProblem(chordFromEvent(ctrl("End", { shiftKey: true }), false)!, false));
    assert.ok(chordProblem(chordFromEvent(ctrl("V", { code: "KeyV", shiftKey: true }), false)!, false));
  });

  it("include Option with a character on macOS only", () => {
    const typed = chordFromEvent(press("˚", { altKey: true, code: "KeyK" }), true)!;
    assert.equal(typed, "Alt+k");
    assert.match(chordProblem(typed, true) ?? "", /types a character/);
    for (const chord of ["Alt+Shift+k", "Alt+1", "Alt+space"]) assert.ok(chordProblem(chord, true), chord);
    for (const chord of ["Alt+k", "Alt+Shift+k"]) assert.equal(chordProblem(chord, false), null, chord);
    assert.equal(chordProblem("Mod+Alt+b", true), null);
    assert.equal(chordProblem("Alt+F2", true), null);
    // A rule saved on another computer does not run while a character is typed here.
    const own = bindings([{ key: "Alt+k", command: "projects" }], shipped, true);
    assert.equal(commandFor(press("˚", { altKey: true, code: "KeyK" }), own, anywhere, true), undefined);
    const panel = press("∫", { altKey: true, metaKey: true, code: "KeyB" });
    assert.equal(commandFor(panel, bindings([], shipped, true), thread, true), "panel");
  });

  it("show arrow keys as arrows", () => {
    assert.equal(formatKeyChord("Mod+Alt+arrowleft", "Ctrl"), "Ctrl+Alt+←");
    assert.equal(formatKeyChord("Alt+arrowup", "Ctrl"), "Alt+↑");
  });
});

describe("punctuation typed on a letter key", () => {
  it("goes to the physical key when no binding has what was typed (Thai)", () => {
    const thai = ctrl("?", { code: "KeyM", shiftKey: true });
    assert.equal(commandFor(thai, bindings(), thread, false), "model-picker");
    // A binding for what was typed goes first.
    const own = bindings([{ key: "Mod+Shift+?", command: "projects" }]);
    assert.equal(commandFor(thai, own, thread, false), "projects");
  });

  it("stays what was typed on AZERTY", () => {
    // The US M key types a comma, and M sits where US keyboards have the semicolon.
    assert.equal(commandFor(ctrl(",", { code: "KeyM" }), bindings(), anywhere, false), "settings");
    assert.equal(commandFor(ctrl("M", { code: "Semicolon", shiftKey: true }), bindings(), thread, false), "model-picker");
    assert.equal(chordFromEvent(ctrl(",", { code: "KeyM" }), false), "Mod+,");
  });
});

describe("Mod+P", () => {
  it("is told apart from other keys, so that it never opens the print dialog", () => {
    assert.ok(isPrintKey(ctrl("p"), false));
    assert.ok(isPrintKey(press("p", { metaKey: true }), true));
    assert.ok(isPrintKey(ctrl("з", { code: "KeyP" }), false));
    for (const event of [press("p"), ctrl("p", { shiftKey: true }), ctrl("p", { altKey: true }), ctrl("o")])
      assert.equal(isPrintKey(event, false), false);
  });
});
