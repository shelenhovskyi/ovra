// What the Coordinator's turn shows while it goes: the step it runs now in a
// few words ("Running git log -3", "Reading src/app.ts"), else Thinking
// before its first words and Working after them (it reads and runs between
// its messages, and the last words stay up meanwhile).

import { nowLine } from "../agents/steps";
import type { Streamed } from "./thread.svelte";

export function turnLine(streamed: Streamed | null, root: string | null): string {
  if (streamed?.doing) return nowLine({ state: "working" }, streamed.doing, [], false, root) ?? "Working";
  return streamed?.text ? "Working" : "Thinking";
}
