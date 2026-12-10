// What the Coordinator's turn shows while it goes: what it does now in a
// manager's words ("Looking through the project", "Checking"), never the
// command or file itself (owner, 2026-12-10), else Thinking before its first
// words and Working after them (it reads and runs between its messages, and
// the last words stay up meanwhile).

import type { ToolKind } from "../lib/protocol";
import type { Streamed } from "./thread.svelte";

const DOING: Partial<Record<ToolKind, string>> = {
  read: "Looking through the project",
  search: "Looking through the project",
  execute: "Checking",
  fetch: "Looking it up",
  edit: "Making changes",
  delete: "Making changes",
  move: "Making changes",
  think: "Thinking",
};

export function turnLine(streamed: Streamed | null): string {
  if (streamed?.doing) return DOING[streamed.doing.call.kind] ?? "Working";
  return streamed?.text ? "Working" : "Thinking";
}
