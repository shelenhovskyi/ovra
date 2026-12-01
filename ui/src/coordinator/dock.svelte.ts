// The one new-task box of the window (docs/specs/redesign-list.md, track P):
// the Coordinator page's dock and the `Mod+N` "Tell the Coordinator" box
// over a task are the same box, so a draft typed in one is there in the
// other. Its options are the board's (`home/new-task.svelte.ts`); what it
// starts joins the Coordinator conversation (`from_coordinator`).

import { contextDrafts } from "../agents/context.svelte";
import { agentPrefs } from "../agents/prefs.svelte";
import { providers } from "../agents/providers.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import { Composer } from "../home/new-task.svelte";
import type { ProjectId } from "../lib/protocol";
import type { Transport } from "../lib/transport";

export class CoordinatorBox {
  /** The project the window shows; the box starts its tasks there. */
  project = $state<ProjectId | null>(null);
  readonly composer: Composer;

  constructor(transport: Transport) {
    const agents = providers(transport);
    this.composer = new Composer(
      agentSessions(transport),
      claudeAccounts(transport),
      contextDrafts(transport),
      () => this.project,
      { prefs: agentPrefs, startable: () => agents.startable },
    );
    this.composer.fromCoordinator = true;
  }
}

const instances = new WeakMap<Transport, CoordinatorBox>();

export function coordinatorBox(transport: Transport): CoordinatorBox {
  let box = instances.get(transport);
  if (!box) {
    box = new CoordinatorBox(transport);
    instances.set(transport, box);
  }
  return box;
}
