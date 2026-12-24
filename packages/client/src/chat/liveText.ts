// The text of an answer while it is written: what is saved of it, and the live output that is ahead
// of that. Both cover the same text, each up to its own place, so they are joined by position and
// never simply added up. The saved text is right whenever the two disagree.

/**
 * Live output without a gap. `start` is its place in the whole text, once that is known; `isFound`
 * when only the text itself told it.
 */
type Stretch = { text: string; start?: number; isFound?: boolean };
/** A place in the text, which can be told before its position is known. */
export type Place = { stretch: Stretch; offset: number };

/** A shorter overlap can be a coincidence. */
const SURE = 8;

/** Lengths of the starts of `text`, from `SURE` on, that `saved` ends with. */
function overlaps(saved: string, text: string): number[] {
  const found: number[] = [];
  let at = text ? saved.indexOf(text[0], Math.max(0, saved.length - text.length)) : -1;
  for (; at !== -1 && at <= saved.length - SURE; at = saved.indexOf(text[0], at + 1))
    if (text.startsWith(saved.slice(at))) found.push(saved.length - at);
  return found;
}

/**
 * Where `text` goes on after the end of `saved`. What they share does not tell when it comes more
 * than once, such as a line of a table: more output or more saved text has to.
 */
function placeAfter(saved: string, text: string): number | undefined {
  const [overlap, ...others] = overlaps(saved, text);
  if (!overlap || others.length) return undefined;
  const start = saved.length - overlap;
  const shared = saved.slice(start);
  const isRepeated = saved.indexOf(shared) < start || text.startsWith(shared, overlap);
  return isRepeated ? undefined : start;
}

export class LiveText {
  #saved = "";
  #live: Stretch;
  /**
   * What was saved when the run was found resting, without what came of it since: output can still
   * be the rest of it, and only be late. Undefined once all output is new.
   */
  #late?: string;
  /** Output that is part of `#late` so far, and not shown a second time. */
  #held = "";
  /** What was held back last and left out. */
  #leftOut = "";
  /** The answer ended, and only what is saved of it counts. */
  #isSettled = false;

  /** `fromStart`: every output of the answer is going to arrive here. */
  constructor(fromStart: boolean) {
    this.#live = { text: "", start: fromStart ? 0 : undefined };
  }

  append(text: string): void {
    if (this.#late === undefined) {
      this.#live.text += text;
      return;
    }
    this.#held += text;
    if (!this.#late.includes(this.#held)) this.settle();
  }

  /** The run did something else, so all that it wrote before that has arrived. */
  settle(): void {
    if (this.#late === undefined || !this.#held) return;
    const at = this.#late.indexOf(this.#held);
    if (at === -1) {
      this.#live.text += this.#held;
      this.#late = undefined;
    } else {
      this.#leftOut = this.#held;
      this.#late = this.#late.slice(at + this.#held.length);
    }
    this.#held = "";
  }

  /** An event told of what the run was resting for: all that it wrote before that has arrived. */
  goOn(): void {
    this.settle();
    this.#late = undefined;
  }

  /**
   * `resting`: nothing was being written when `saved` was read. So it has all output from before
   * then, whether that arrived already or comes late, and new output goes on after it.
   */
  save(saved: string, resting: boolean): void {
    if (saved !== this.#saved) {
      this.settle();
      const since = saved.startsWith(this.#saved) ? saved.slice(this.#saved.length) : "";
      const isAgain = since.startsWith(this.#leftOut) || this.#leftOut.startsWith(since);
      // What was left out was not late: the run said the same again, and it is saved twice now.
      if (since && this.#leftOut && isAgain && this.#isAtEnd) {
        this.#live.text += this.#leftOut;
        this.#late = undefined;
      }
      this.#leftOut = "";
    }
    const { text, start } = this.#live;
    if (start !== undefined && !text.startsWith(saved.slice(start, start + text.length)))
      this.interrupt();
    this.#saved = saved;
    if (!resting || this.#live.start !== undefined || !saved.endsWith(this.#live.text)) return;
    this.#live.start = saved.length - this.#live.text.length;
    this.#late = saved;
  }

  /**
   * The answer ended. `isWhole`: all of it is saved. Otherwise its last output may not be, and stays
   * where its place is certain.
   */
  end(isWhole: boolean): void {
    this.settle();
    this.#isSettled = isWhole || this.#live.isFound === true;
  }

  /** Output may be missing from here on. */
  interrupt(): void {
    // What was marked in the old stretch keeps its place.
    this.#live.start ??= Math.max(0, this.#saved.length - this.#live.text.length);
    this.#live = { text: "" };
    this.#late = undefined;
    this.#held = "";
    this.#leftOut = "";
  }

  /** The live output ends where the saved text does. */
  get #isAtEnd(): boolean {
    const { text, start } = this.#live;
    return start !== undefined && start + text.length === this.#saved.length;
  }

  /** Done when the text is asked for: one piece of output says less than all that arrived. */
  #join(): void {
    if (this.#live.start !== undefined) return;
    const start = placeAfter(this.#saved, this.#live.text);
    if (start !== undefined) Object.assign(this.#live, { start, isFound: true });
  }

  /** The text as far as it is known. */
  get whole(): string {
    if (this.#isSettled) return this.#saved;
    this.#join();
    const { text, start } = this.#live;
    if (start === undefined || start + text.length <= this.#saved.length) return this.#saved;
    return this.#saved + text.slice(this.#saved.length - start);
  }

  /** Output that cannot be shown before more of the answer is saved. */
  get isWaiting(): boolean {
    this.#join();
    const { text, start } = this.#live;
    return start === undefined && text !== "" && !this.#saved.endsWith(text);
  }

  here(): Place {
    this.settle();
    return { stretch: this.#live, offset: this.#live.text.length };
  }

  isHere({ stretch, offset }: Place): boolean {
    return stretch === this.#live && offset === this.#live.text.length && !this.#held;
  }

  positionOf({ stretch, offset }: Place): number {
    return stretch.start === undefined ? Infinity : stretch.start + offset;
  }

  /** The live output from `position` on, when it is certain that all of it since then arrived. */
  since(position: number): string | undefined {
    const { text, start, isFound } = this.#live;
    if (start === undefined || isFound || position < start) return undefined;
    return text.slice(position - start);
  }
}
