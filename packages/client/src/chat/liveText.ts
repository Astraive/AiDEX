// The text of an answer while it is written: what is saved of it, and the live output that is ahead
// of that. Both cover the same text, each up to its own place, so they are joined by position and
// never simply added up. The saved text is right whenever the two disagree.

/** Live output without a gap. `start` is its place in the whole text, once that is known. */
type Stretch = { text: string; start?: number };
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

export class LiveText {
  #saved = "";
  #live: Stretch;

  /** `fromStart`: every output of the answer is going to arrive here. */
  constructor(fromStart: boolean) {
    this.#live = { text: "", start: fromStart ? 0 : undefined };
  }

  append(text: string): void {
    this.#live.text += text;
    this.#join();
  }

  /** `resting`: nothing was being written when `saved` was read, so new output goes on after it. */
  save(saved: string, resting: boolean): void {
    const { text, start } = this.#live;
    if (start !== undefined && !text.startsWith(saved.slice(start, start + text.length)))
      this.interrupt();
    this.#saved = saved;
    if (resting && !this.#live.text) this.#live.start ??= saved.length;
    this.#join();
  }

  /** Output may be missing from here on. */
  interrupt(): void {
    // What was marked in the old stretch keeps its place.
    this.#live.start ??= Math.max(0, this.#saved.length - this.#live.text.length);
    this.#live = { text: "" };
  }

  #join(): void {
    const { text, start } = this.#live;
    if (start !== undefined) return;
    // Several of them mean repeated text, where more output or more saved text tells which is right.
    const [overlap, ...others] = overlaps(this.#saved, text);
    if (overlap && !others.length) this.#live.start = this.#saved.length - overlap;
  }

  /** The text as far as it is known. */
  get whole(): string {
    const { text, start } = this.#live;
    if (start === undefined || start + text.length <= this.#saved.length) return this.#saved;
    return this.#saved + text.slice(this.#saved.length - start);
  }

  /** Output that cannot be shown before more of the answer is saved. */
  get isWaiting(): boolean {
    const { text, start } = this.#live;
    return start === undefined && text !== "" && !this.#saved.endsWith(text);
  }

  here(): Place {
    return { stretch: this.#live, offset: this.#live.text.length };
  }

  isHere({ stretch, offset }: Place): boolean {
    return stretch === this.#live && offset === this.#live.text.length;
  }

  positionOf({ stretch, offset }: Place): number {
    return stretch.start === undefined ? Infinity : stretch.start + offset;
  }

  /** The live output from `position` on, when all of it since then arrived. */
  since(position: number): string | undefined {
    const { text, start } = this.#live;
    return start === undefined || position < start ? undefined : text.slice(position - start);
  }
}
