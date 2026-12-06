// A finger held on the simulator's screen (docs/specs/simulator.md): a drag or a wheel moves it live, so the screen
// follows the pointer instead of replaying a swipe after release.

import { type DeviceId, SCREEN_SPAN, type SimInput, type TouchPhase } from "../lib/protocol/simulator";

type Point = { x: number; y: number };

/** Sends one step to `device`; false when it failed. */
export type SendTouch = (device: DeviceId, input: SimInput) => Promise<boolean>;

/** A finger that stood this long before it lifts would fling: iOS sees speed in the last moves. */
const STILL_MS = 60;
/** Steps a still finger shivers by before it lifts, so iOS sees no speed and does not fling. */
const SHIVER = 6;
const FRAME_MS = 16;
/** One point of a phone's ~870-point height, in ten-thousandths. */
const NUDGE = 12;
/** A wheel or trackpad that paused this long has ended its scroll: long enough that one scroll after another keeps the finger, as a new one costs AXe ~0.5 s. */
const WHEEL_END_MS = 400;

const wait = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));
const clamp = (v: number) => Math.min(SCREEN_SPAN, Math.max(0, Math.round(v)));

/** One contact, from its down to its up: a new down never changes an old contact's state. */
type Contact = {
  device: DeviceId;
  at: Point;
  next: Point | null;
  pumping: Promise<void> | null;
  moved: boolean;
  movedAt: number;
  /** Lifted, or lifting: its moves stop. */
  lifting: boolean;
  /** Whether its down went through. */
  down: Promise<boolean>;
};

export class Finger {
  /** A down failed (an AXe without held touches): the panel swipes on release instead, until `reset`. */
  broken = false;
  /** Steps go out one contact after another: a new contact goes down after the last one is up. */
  private chain: Promise<unknown> = Promise.resolve();
  private contact: Contact | null = null;
  /** Where a wheel scroll began, while one goes on. */
  private wheelFrom: Point | null = null;
  private wheelEnd: ReturnType<typeof setTimeout> | undefined;

  constructor(private readonly send: SendTouch) {}

  private step(c: Contact, phase: TouchPhase, at: Point): Promise<boolean> {
    return this.send(c.device, { kind: "touch", phase, x: at.x, y: at.y });
  }

  /** Lets the next drag try a held finger again (another device, AXe installed again). */
  reset(): void {
    this.cancel();
    this.broken = false;
  }

  /** Puts a finger down on `device` at `at` (ten-thousandths of the screen). */
  down(device: DeviceId, at: Point): void {
    this.endWheel();
    if (this.contact) void this.lift(this.contact);
    const before = this.chain;
    const c: Contact = {
      device,
      at,
      next: null,
      pumping: null,
      moved: false,
      movedAt: 0,
      lifting: false,
      down: Promise.resolve(false),
    };
    c.down = before.then(async () => {
      const ok = await this.step(c, "down", at);
      if (!ok) {
        this.broken = true;
        c.lifting = true;
      }
      return ok;
    });
    this.chain = c.down;
    this.contact = c;
  }

  /** Moves the held finger; moves that pile up while one is sent collapse into the latest. */
  move(at: Point): void {
    const c = this.contact;
    if (!c || c.lifting) return;
    const last = c.next ?? c.at;
    if (last.x === at.x && last.y === at.y) return;
    c.next = at;
    c.pumping ??= this.pump(c);
  }

  private async pump(c: Contact): Promise<void> {
    await c.down;
    while (c.next && !c.lifting) {
      const at = c.next;
      c.next = null;
      c.at = at;
      c.moved = true;
      c.movedAt = Date.now();
      await this.step(c, "move", at);
    }
    c.pumping = null;
  }

  /** Lifts the finger at `at`; one that stood still first shivers by a point, so the list stops where it is. */
  up(at?: Point): Promise<void> {
    const c = this.contact;
    if (!c) return this.chain.then(() => undefined);
    if (at) this.move(at);
    return this.lift(c);
  }

  private lift(c: Contact): Promise<void> {
    if (this.contact === c) this.contact = null;
    const lifted = (async () => {
      const ok = await c.down;
      await c.pumping;
      if (!ok || c.lifting) return;
      c.lifting = true;
      if (c.moved && Date.now() - c.movedAt >= STILL_MS) {
        for (let i = 0; i < SHIVER; i++) {
          await this.step(c, "move", { x: c.at.x, y: clamp(c.at.y + (i % 2 === 0 ? NUDGE : 0)) });
          await wait(FRAME_MS);
        }
      }
      await this.step(c, "up", c.at);
    })();
    this.chain = Promise.all([this.chain, lifted]);
    return lifted;
  }

  /** A wheel or trackpad scroll on `device` by `by` (ten-thousandths, as the page scrolls) with the pointer at `at`. */
  wheel(device: DeviceId, at: Point, by: Point): void {
    if (this.broken) return;
    if (!this.wheelFrom) {
      if (this.contact) return;
      this.down(device, at);
      this.wheelFrom = at;
    }
    const c = this.contact;
    if (!c) return;
    // The content goes the way the page would: the finger the other way.
    const last = c.next ?? c.at;
    const to = { x: clamp(last.x - by.x), y: clamp(last.y - by.y) };
    this.move(to);
    clearTimeout(this.wheelEnd);
    if (to.y === 0 || to.y === SCREEN_SPAN || to.x === 0 || to.x === SCREEN_SPAN) {
      // Out of room: lift and start again where the scroll began.
      const from = this.wheelFrom ?? at;
      this.wheelFrom = null;
      this.down(device, from);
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

  /** Lifts any finger: the pointer left, the window lost focus, the panel closed, the device changed. */
  cancel(): void {
    this.endWheel();
    void this.up();
  }
}
