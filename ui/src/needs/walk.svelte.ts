// Next (`Mod+J`, "Next · N left"): one walk over the Needs you list per
// window, shared by the key and every Next button, so it never lands on the
// same thing twice (ADR 0022). Going to an entry opens its task's sheet and
// focuses the thing itself, never a button: the element that shows an
// entry carries `data-need` = its key (the approval box does); without one,
// its task's card or sheet carries `data-need-lead` = the task's lead.

import { tick } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { focusWhenDrawn } from "../kit/drawn";
import { unowned } from "../kit/unowned.svelte";
import type { Transport } from "../lib/transport";
import type { TaskTab, Workspace } from "../shell/workspace.svelte";
import { type LiveNeeds, liveNeeds } from "./live.svelte";
import { projectOfNeed, towardProject } from "./project";
import { type Need, nextPart, nextTask } from "./queue";

/** The sheet tab an entry is shown in. */
export function tabFor(need: Need): TaskTab {
  return need.kind === "review" || need.what === "check" || need.what === "pr-check" ? "review" : "conversation";
}

/** Opens `need`'s task in the sheet, on the part and tab that show it: in its own project. */
async function openNeed(transport: Transport, workspace: Workspace, need: Need): Promise<void> {
  await towardProject(transport, workspace, projectOfNeed(transport, need), () =>
    workspace.openSheet({
      kind: "task",
      session: need.lead,
      tab: tabFor(need),
      ...(need.session !== need.lead ? { part: need.session } : {}),
    }),
  );
}

/** Opens `need`'s task and focuses the thing itself (`data-need`), else its task (`data-need-lead`). */
export async function showNeed(transport: Transport, workspace: Workspace, need: Need): Promise<void> {
  await openNeed(transport, workspace, need);
  await tick();
  // A review bar may load its review a moment later: its task holds the focus until then.
  focusWhenDrawn(
    () => document.querySelector<HTMLElement>(`[data-need="${CSS.escape(need.key)}"]`),
    document.querySelector<HTMLElement>(`[data-need-lead="${CSS.escape(need.lead)}"]`),
  );
}

export class NeedsWalk {
  /** Entries the walk went to; an entry that stopped waiting drops out. */
  readonly #seen = new SvelteSet<string>();
  readonly #live: LiveNeeds;
  readonly #transport: Transport;

  /** How many entries the walk has not been to. */
  readonly left = $derived.by(() => this.#live.list.filter((n) => !this.#seen.has(n.key)).length);

  constructor(transport: Transport, live: LiveNeeds) {
    this.#transport = transport;
    this.#live = live;
  }

  /** Goes to the next entry; false when nothing else needs the person. */
  async go(workspace: Workspace): Promise<boolean> {
    const keys = new Set(this.#live.list.map((n) => n.key));
    for (const key of this.#seen) if (!keys.has(key)) this.#seen.delete(key);
    const sheet = workspace.place.sheet;
    const need = nextTask(this.#live.list, this.#seen, sheet?.kind === "task" ? sheet.session : null);
    if (!need) return false;
    this.#seen.add(need.key);
    await showNeed(this.#transport, workspace, need);
    return true;
  }

  /** Goes to what waits in the next part of the task on screen; false when nothing else of it waits. */
  async goPart(workspace: Workspace): Promise<boolean> {
    const sheet = workspace.place.sheet;
    if (sheet?.kind !== "task") return false;
    const need = nextPart(this.#live.list, sheet.session, sheet.part ?? sheet.session);
    if (!need) return false;
    this.#seen.add(need.key);
    await showNeed(this.#transport, workspace, need);
    return true;
  }
}

const instances = new WeakMap<Transport, NeedsWalk>();

export function needsWalk(transport: Transport): NeedsWalk {
  let walk = instances.get(transport);
  if (!walk) {
    walk = unowned(() => new NeedsWalk(transport, liveNeeds(transport)));
    instances.set(transport, walk);
  }
  return walk;
}
