// A finger held on the simulator's screen (docs/specs/simulator.md): a drag or a wheel moves it live, so the screen
// follows the pointer instead of replaying a swipe after release.

import { SCREEN_SPAN, type SimInput, type TouchPhase } from "../lib/protocol/simulator";

type Point = { x: number; y: number };

/** Sends one step; false when it failed. */
export type SendTouch = (input: SimInput) => Promise<boolean>;

/** A finger that stood this long before it lifts would fling: iOS sees speed in the last moves. */
const STILL_MS = 60;
/** Steps a still finger shivers by before it lifts, so iOS sees no speed and does not fling. */
const SHIVER = 6;
const FRAME_MS = 16;
/** One point of a phone's ~870-point height, in ten-thousandths. */
const NUDGE = 12;
/** A wheel or trackpad that paused this long has ended its scroll. */
const WHEEL_END_MS = 150;

const wait = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));
const clamp = (v: number) => Math.min(SCREEN_SPAN, Math.max(0, Math.round(v)));

export class Finger {
  /** A down failed (an AXe without held touches): the panel swipes on release instead. */
  broken = false;
  private chain: Promise<unknown> = Promise.resolve();
  private held = false;
  private at: Point = { x: 0, y: 0 };
  private next: Point | null = null;
  private pumping: Promise<void> | null = null;
  private movedAt = 0;
  private moved = false;
  /** Where a wheel scroll began, while one goes on. */
  private wheelFrom: Point | null = null;
  private wheelEnd: ReturnType<typeof setTimeout> | undefined;

  constructor(private readonly send: SendTouch) {}

  private step(phase: TouchPhase, at: Point): Promise<boolean> {
    return this.send({ kind: "touch", phase, x: at.x, y: at.y });
  }

  /** Puts the finger down at `at` (ten-thousandths of the screen). */
  down(at: Point): void {
    this.endWheel();
    this.held = true;
    this.at = at;
    this.moved = false;
    this.chain = this.chain.then(async () => {
      if (!(await this.step("down", at))) {
        this.broken = true;
        this.held = false;
      }
    });
  }

  /** Moves the held finger; moves that pile up while one is sent collapse into the latest. */
  move(at: Point): void {
    if (!this.held) return;
    const last = this.next ?? this.at;
    if (last.x === at.x && last.y === at.y) return;
    this.next = at;
    this.pumping ??= this.pump();
  }

  private async pump(): Promise<void> {
    await this.chain;
    while (this.next && this.held) {
      const at = this.next;
      this.next = null;
      this.at = at;
      this.moved = true;
      this.movedAt = Date.now();
      await this.step("move", at);
    }
    this.pumping = null;
  }

  /** Lifts the finger at `at`; one that stood still first shivers by a point, so the list stops where it is. */
  up(at?: Point): Promise<void> {
    if (!this.held) return this.chain.then(() => undefined);
    if (at) this.move(at);
    const lifted = (async () => {
      await this.chain;
      await this.pumping;
      if (!this.held) return;
      if (this.moved && Date.now() - this.movedAt >= STILL_MS) {
        for (let i = 0; i < SHIVER; i++) {
          const { x, y } = this.at;
          await this.step("move", { x, y: clamp(y + (i % 2 === 0 ? NUDGE : 0)) });
          await wait(FRAME_MS);
        }
      }
      this.held = false;
      await this.step("up", this.at);
    })();
    this.chain = lifted;
    return lifted;
  }

  /** A wheel or trackpad scroll by `by` (ten-thousandths, as the page scrolls) with the pointer at `at`. */
  wheel(at: Point, by: Point): void {
    if (this.broken) return;
    if (!this.wheelFrom) {
      if (this.held) return;
      this.down(at);
      this.wheelFrom = at;
    }
    // The content goes the way the page would: the finger the other way.
    const last = this.next ?? this.at;
    const to = { x: clamp(last.x - by.x), y: clamp(last.y - by.y) };
    const edge = to.y === 0 || to.y === SCREEN_SPAN || to.x === 0 || to.x === SCREEN_SPAN;
    this.move(to);
    clearTimeout(this.wheelEnd);
    if (edge) {
      // Out of room: lift and start again where the scroll began.
      const from = this.wheelFrom;
      void this.up();
      this.wheelFrom = null;
      this.down(from);
      this.wheelFrom = from;
    }
    this.wheelEnd = setTimeout(() => this.endWheel(), WHEEL_END_MS);
  }

  private endWheel(): void {
    clearTimeout(this.wheelEnd);
    if (!this.wheelFrom) return;
    this.wheelFrom = null;
    void this.up();
  }

  /** Lifts any finger: the pointer left, the window lost focus, the panel closed. */
  cancel(): void {
    this.endWheel();
    void this.up();
  }
}
