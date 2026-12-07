// The frame rate readout (Settings > Extras > Frame rate): frames a second and
// the slowest frame of each second, from requestAnimationFrame. The release
// app has no Web Inspector, so this is how a 120 Hz display and freezes while
// scrolling are checked there (docs/design/scrolling.md).

export type FrameReading = { fps: number; slowest: number };

/** Counts frames by their timestamps; each full second gives one reading. */
export class FrameMeter {
  #start: number | null = null;
  #last: number | null = null;
  #frames = 0;
  #slowest = 0;

  /** Notes a frame drawn at `now` (ms); returns the reading when a second is full. */
  frame(now: number): FrameReading | null {
    if (this.#last !== null) this.#slowest = Math.max(this.#slowest, now - this.#last);
    this.#last = now;
    if (this.#start === null) {
      this.#start = now;
      return null;
    }
    this.#frames += 1;
    const span = now - this.#start;
    if (span < 1000) return null;
    const reading = { fps: Math.round((this.#frames * 1000) / span), slowest: Math.round(this.#slowest) };
    this.#start = now;
    this.#frames = 0;
    this.#slowest = 0;
    return reading;
  }
}

/** Runs `meter` on `win`'s frames, telling `show` each reading; returns the stop. */
export function watchFrames(win: Window, show: (reading: FrameReading) => void): () => void {
  const meter = new FrameMeter();
  let id = 0;
  const step = (now: number) => {
    const reading = meter.frame(now);
    if (reading) show(reading);
    id = win.requestAnimationFrame(step);
  };
  id = win.requestAnimationFrame(step);
  return () => win.cancelAnimationFrame(id);
}
