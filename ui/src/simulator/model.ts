// The Simulator tab (docs/specs/simulator.md): when it shows, and how a
// press on the screen becomes a tap or a swipe.

import {
  SCREEN_SPAN,
  type SimDevice,
  type SimInput,
  type SimKey,
  type SimulatorStatus,
} from "../lib/protocol/simulator";

/** On a Mac with Xcode, for a project that looks like a mobile app or while a simulator runs. */
export function showsTab(status: SimulatorStatus | null): boolean {
  return !!status?.available && (status.mobile || status.devices.some((d) => d.booted));
}

type Rect = { left: number; top: number; width: number; height: number };
type Point = { x: number; y: number };

/** A point in the drawn screen as ten-thousandths of its width and height, kept on the screen. */
export function onScreen(rect: Rect, point: Point): Point {
  const part = (v: number, size: number) =>
    size > 0 ? Math.min(SCREEN_SPAN, Math.max(0, Math.round((v / size) * SCREEN_SPAN))) : 0;
  return {
    x: part(point.x - rect.left, rect.width),
    y: part(point.y - rect.top, rect.height),
  };
}

/**
 * The running simulator to show, and the other project that holds it (`null` when none does). The open task's
 * own comes first (one its lead or parts used last), then the one the project used last, then one the project
 * holds, then one nobody holds; another project's shows only when nothing else runs.
 */
export function shownDevice(
  status: SimulatorStatus,
  task: readonly string[] = [],
): { device: SimDevice; whose: string | null } | null {
  const running = new Map(status.devices.filter((d) => d.booted).map((d) => [d.id, d]));
  const uses = status.uses;
  const elsewhere = status.elsewhere;
  const held = (id: string) => elsewhere.find((h) => h.device === id)?.project ?? null;
  const pick = (id: string | undefined) => (id === undefined ? undefined : running.get(id));
  const ours =
    pick(uses.find((u) => u.session !== undefined && task.includes(u.session) && running.has(u.device))?.device) ??
    pick(uses.find((u) => running.has(u.device))?.device) ??
    pick(status.shared.find((id) => running.has(id))) ??
    [...running.values()].find((d) => held(d.id) === null);
  if (ours) return { device: ours, whose: null };
  const theirs = [...running.values()][0];
  return theirs ? { device: theirs, whose: held(theirs.id) } : null;
}

/** Typed text goes in once it reaches this many bytes, under the core's 1000. */
export const TEXT_FLUSH = 900;

/** A press that moved less than this many CSS pixels is a tap. */
export const STILL = 8;

/** A press from `down` to `up` on the drawn screen: a tap where it began, else a swipe. */
export function gesture(rect: Rect, down: Point, up: Point): SimInput {
  const from = onScreen(rect, down);
  if (Math.hypot(up.x - down.x, up.y - down.y) < STILL) return { kind: "tap", x: from.x, y: from.y };
  const to = onScreen(rect, up);
  return {
    kind: "swipe",
    from_x: from.x,
    from_y: from.y,
    to_x: to.x,
    to_y: to.y,
  };
}

/**
 * A key the panel passes on as a key, not as text: deleting and moving in a field. Tab is left to
 * the page, so a keyboard user can leave the screen; Command-A matches on `code` for any layout.
 */
export function pressed(event: Pick<KeyboardEvent, "key" | "code" | "metaKey" | "ctrlKey" | "altKey">): SimKey | null {
  if (event.ctrlKey || event.altKey) return null;
  if (event.metaKey) return event.code === "KeyA" ? "select_all" : null;
  return KEYS[event.key] ?? null;
}

const KEYS: Partial<Record<string, SimKey>> = {
  Backspace: "backspace",
  Delete: "delete",
  Escape: "escape",
  ArrowLeft: "left",
  ArrowRight: "right",
  ArrowUp: "up",
  ArrowDown: "down",
};

/** What a key press types into the simulator, or null for a key it does not take. */
export function typed(event: Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey" | "altKey">): string | null {
  if (event.metaKey || event.ctrlKey) return null;
  if (event.key === "Enter") return "\n";
  return event.key.length === 1 ? event.key : null;
}
