// What a task's sheet hands to the Coordinator field (redesign plan, I1): a
// research report to turn into a task, which the person finishes and
// starts, or a signed-out task to start again with a signed-in account,
// which starts at once. The board takes it (`Board.svelte`).

import type { AgentKind, AgentModel, SessionId } from "../lib/protocol";
import type { How } from "./new-task.svelte";

export type HandOff = {
  text: string;
  how: How;
  agent?: AgentKind;
  /** Claude only: the account to start with; left out, the project's. */
  account?: string | null;
  model?: AgentModel | null;
  /** Start at once in place of this session, which goes to the archive; left out, the field opens with the text. */
  replaces?: SessionId;
};

export const handOffs = $state<{ waiting: HandOff | null }>({ waiting: null });

export function handOff(what: HandOff): void {
  handOffs.waiting = what;
}
