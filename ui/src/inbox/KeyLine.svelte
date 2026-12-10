<script lang="ts">
// "config.ts:12 looks like an AWS key", above Keep and in the pull request dialog
// (`review.warnings`, kind `key`). Several: "3 places look like keys", which
// opens to each. Remove from change drops the hunk that added the line
// (`review.discard_hunk`, Undo beside it); It's fine is remembered for that
// line in this task. Never blocks Keep or Push.
import UndoLine from "../kit/UndoLine.svelte";
import type { ReviewItem, ReviewWarning } from "../lib/protocol";
import { hunkAdding, type KeyPlace, keyPlaces, keysHeadline, placeLine } from "./keys";
import type { ReviewInbox } from "./reviews.svelte";

let {
  inbox,
  items,
  expected,
  onchanged,
}: {
  inbox: ReviewInbox;
  /** Remove from change is offered for open items only: a kept item's lines are already in the project. */
  items: readonly ReviewItem[];
  /** The fingerprint the person reviewed: Remove from change and Undo are refused when the files are no longer those. */
  expected?: string | null;
  /**
   * After a press, done or refused: the item's fingerprint the core
   * answered when it checked `expected` and acted, else null.
   */
  onchanged?: (checked: string | null) => void;
} = $props();

let read = $state<{ id: string; warnings: ReviewWarning[] }[]>([]);
let open = $state(false);
let busy = $state(false);
/** The item whose hunk Remove from change dropped, for Undo. */
let removed = $state<string | null>(null);
let error = $state<string | null>(null);

$effect(() => {
  // Read again whenever the core says an item changed.
  const ids = items.map((i) => i.id);
  void inbox.changes;
  for (const item of items) void item.files;
  let live = true;
  Promise.all(ids.map(async (id) => ({ id, warnings: await inbox.warnings(id).catch(() => []) }))).then((all) => {
    if (live) read = all;
  });
  return () => {
    live = false;
  };
});

const places = $derived(keyPlaces(read.filter((r) => items.some((i) => i.id === r.id))));
const headline = $derived(keysHeadline(places));
const one = $derived(places.length === 1 ? places[0] : undefined);

function removable(place: KeyPlace): boolean {
  return items.some((i) => i.id === place.id && i.state === "open");
}

/** The answer's fingerprint, when the core acted against the one the person reviewed. */
function checked(asked: string | undefined, done: ReviewItem | null): string | null {
  return asked !== undefined && done ? done.fingerprint : null;
}

async function remove(place: KeyPlace): Promise<void> {
  if (busy) return;
  busy = true;
  error = null;
  try {
    const hunk = hunkAdding((await inbox.diff(place.id, place.path)).patch, place.line);
    if (!hunk) {
      error = "That line changed since; look at it in the changes.";
      return;
    }
    const asked = expected ?? undefined;
    const done = await inbox.discardHunk(place.id, place.path, hunk, asked);
    if (done) removed = place.id;
    onchanged?.(checked(asked, done));
  } finally {
    busy = false;
  }
}

async function undo(): Promise<void> {
  const id = removed;
  if (busy || !id) return;
  busy = true;
  try {
    const asked = expected ?? undefined;
    const done = await inbox.undoDiscard(id, asked);
    if (done) removed = null;
    onchanged?.(checked(asked, done));
  } finally {
    busy = false;
  }
}

async function fine(place: KeyPlace): Promise<void> {
  if (busy) return;
  busy = true;
  error = null;
  try {
    await inbox.keyFine(place.id, place.path, place.line);
  } catch (e) {
    error = e instanceof Error ? e.message : String(e);
  } finally {
    busy = false;
  }
}
</script>

{#snippet actions(place: KeyPlace)}
  {#if removable(place)}
    <button type="button" class="btn sm" aria-disabled={busy} onclick={() => void remove(place)}>Remove from change</button>
  {/if}
  <button type="button" class="btn sm quiet" aria-disabled={busy} onclick={() => void fine(place)}>It's fine</button>
{/snippet}

{#if removed}
  <UndoLine text="Removed from the change." {busy} onundo={() => void undo()} testid="key-undo" />
{/if}
{#if headline}
  <div class="keys" role="note" data-testid="key-line">
    <div class="row">
      {#if one}
        <span class="say" title={one.path}>{headline}</span>
        {@render actions(one)}
      {:else}
        <button type="button" class="btn sm quiet" aria-expanded={open} onclick={() => (open = !open)}>{headline}</button>
      {/if}
    </div>
    {#if open && !one}
      <ul>
        {#each places as place (`${place.id}:${place.path}:${place.line}`)}
          <li class="row"><span class="say" title={place.path}>{placeLine(place)}</span>{@render actions(place)}</li>
        {/each}
      </ul>
    {/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </div>
{/if}

<style>
  .keys {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    font: var(--t-small);
    color: var(--warn);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--gap-ctl);
    min-width: 0;
  }
  .say {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
    display: grid;
    gap: 2px;
  }
  .error {
    margin: 0;
  }
</style>
