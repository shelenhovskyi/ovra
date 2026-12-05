// What the transcript's live line reads out. The agent's lines can come
// within a fraction of a second of each other (a plan, "a question waits",
// a decision): read one by one, each cut the last short and only the final
// one was heard. Here a line is read at most once a second; what comes
// meanwhile waits and is read together with the rest (accessibility round, SR-5).

/** The shortest time between two lines, so a screen reader finishes the first. */
export const SPOKEN_GAP_MS = 1000;

export class SpokenQueue {
  /** What the live region holds now. */
  text = $state("");
  private saidAt = Number.NEGATIVE_INFINITY;
  private waiting: string[] = [];
  private timer: ReturnType<typeof setTimeout> | undefined;

  /** `initial`: what is already on screen when the transcript opens; it is not read again. */
  constructor(initial = "") {
    this.text = initial;
  }

  /** The agent said `line`. */
  say(line: string): void {
    if (!line || line === this.text || this.waiting.includes(line)) return;
    const now = Date.now();
    if (this.waiting.length === 0 && now - this.saidAt >= SPOKEN_GAP_MS) {
      this.set(line, now);
      return;
    }
    this.waiting.push(line);
    this.timer ??= setTimeout(() => this.flush(), Math.max(0, this.saidAt + SPOKEN_GAP_MS - now));
  }

  /** The transcript closed: nothing more is read. */
  stop(): void {
    clearTimeout(this.timer);
    this.timer = undefined;
    this.waiting = [];
  }

  private flush(): void {
    this.timer = undefined;
    const line = this.waiting.join(" ");
    this.waiting = [];
    if (line) this.set(line, Date.now());
  }

  private set(line: string, now: number): void {
    this.saidAt = now;
    this.text = line;
  }
}
