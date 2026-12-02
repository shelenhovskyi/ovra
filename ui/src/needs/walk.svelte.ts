// Next (`Mod+J`, "Next · N left"): one walk over the Needs you list per
// window, shared by the key and every Next button, so it never lands on the
// same thing twice (ADR 0022). Going to an entry opens its task's sheet and
// focuses the thing itself, never a button: the element that shows an
// entry carries `data-need` = its key (the approval box does); without one,
// its task's card or sheet carries `data-need-lead` = the task's lead.

import { tick } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { unowned } from "../kit/unowned.svelte";
import type { Transport } from "../lib/transport";
import type { TaskTab, Workspace } from "../shell/workspace.svelte";
import { type LiveNeeds, liveNeeds } from "./live.svelte";
import { type Need, next } from "./queue";

/** The sheet tab an entry is shown in. */
export function tabFor(need: Need): TaskTab {
  return need.kind === "review" || need.what === "check" || need.what === "pr-check" ? "review" : "conversation";
}

/** Opens `need`'s task in the sheet, on the part and tab that show it. */
export function openNeed(workspace: Workspace, need: Need): void {
  workspace.openSheet({
    kind: "task",
    session: need.lead,
    tab: tabFor(need),
    ...(need.session !== need.lead ? { part: need.session } : {}),
  });
}

/** Opens `need`'s task and focuses the thing itself (`data-need`), else its task (`data-need-lead`). */
export async function showNeed(workspace: Workspace, need: Need): Promise<void> {
  openNeed(workspace, need);
  await tick();
  const shown =
    document.querySelector<HTMLElement>(`[data-need="${CSS.escape(need.key)}"]`) ??
    document.querySelector<HTMLElement>(`[data-need-lead="${CSS.escape(need.lead)}"]`);
  shown?.focus();
}

export class NeedsWalk {
  /** Entries the walk went to; an entry that stopped waiting drops out. */
  readonly #seen = new SvelteSet<string>();
  readonly #live: LiveNeeds;

  /** How many entries the walk has not been to. */
  readonly left = $derived.by(() => this.#live.list.filter((n) => !this.#seen.has(n.key)).length);

  constructor(live: LiveNeeds) {
    this.#live = live;
  }

  /** Goes to the next entry; false when nothing else needs the person. */
  async go(workspace: Workspace): Promise<boolean> {
    const keys = new Set(this.#live.list.map((n) => n.key));
    for (const key of this.#seen) if (!keys.has(key)) this.#seen.delete(key);
    const need = next(this.#live.list, this.#seen);
    if (!need) return false;
    this.#seen.add(need.key);
    await showNeed(workspace, need);
    return true;
  }
}

const instances = new WeakMap<Transport, NeedsWalk>();

export function needsWalk(transport: Transport): NeedsWalk {
  let walk = instances.get(transport);
  if (!walk) {
    walk = unowned(() => new NeedsWalk(liveNeeds(transport)));
    instances.set(transport, walk);
  }
  return walk;
}
