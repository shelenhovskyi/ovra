// Where the files end and the open file starts in the project's Code: a
// width beside the editor, or a share of the height above it where the place
// is narrow (the side beside the conversation). The person drags the line
// between them; a double click goes back to the default. Kept per computer.

import { MIN_DOCK, MIN_WIDTH } from "../shell/layout";

const KEY = "ovra.code.panes";

/** The editor beside the files keeps at least this width. */
const EDITOR_MIN = 240;
/** Above the editor, the files keep between these shares of the height. */
const SHARE_MIN = 0.15;
const SHARE_MAX = 0.85;

type Kept = { wide: number | null; stacked: number | null };

function load(): Kept {
  try {
    const kept = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<Kept>;
    const number = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? v : null);
    return { wide: number(kept.wide), stacked: number(kept.stacked) };
  } catch {
    return { wide: null, stacked: null };
  }
}

/** The files' width (beside) and share of the height (above), null for the default. */
export const panes = $state<Kept>(load());

function save(): void {
  try {
    localStorage.setItem(KEY, JSON.stringify(panes));
  } catch {
    // Private mode or full: the split lasts this session.
  }
}

/** The files' width beside an editor in a place `room` wide: never so wide the editor gets cramped. */
export function wideWidth(width: number, room: number): number {
  return Math.round(Math.max(MIN_WIDTH, Math.min(width, room - EDITOR_MIN)));
}

/** The files' share of a place `room` tall when the editor below is `editor` tall. */
export function stackedShare(editor: number, room: number): number {
  if (room <= 0) return 0.4;
  const share = (room - Math.max(MIN_DOCK, editor)) / room;
  return Math.round(Math.min(SHARE_MAX, Math.max(SHARE_MIN, share)) * 1000) / 1000;
}

export function setWide(width: number | null, room: number): void {
  panes.wide = width === null ? null : wideWidth(width, room);
  save();
}

export function setStacked(editor: number | null, room: number): void {
  panes.stacked = editor === null ? null : stackedShare(editor, room);
  save();
}
