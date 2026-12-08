<script lang="ts">
// What Ovra decided for the person after 30 minutes without an answer
// (docs/specs/deferred-questions.md): one quiet line each, "Decided for you:
// <option taken>", the question on hover, and Change to pick another (a note
// on the task's board tells the agent). No label over them and no "Got it"
// (owner, 2026-12-08: the block was too big): the lines go by themselves
// SHOWN_MS after the person could see them (window focused and visible), not
// while the pointer or focus is on them, as the "You answered" lines do.
import { onDestroy } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { taskBoards } from "../board/boards.svelte";
import { duration } from "../kit/motion";
import { useOvra } from "../shell/context";
import { changeNote, type Decided } from "./questions";

let { rows, onseen }: { rows: readonly Decided[]; onseen: (keys: string[]) => void } = $props();

const { transport } = useOvra();
const boards = taskBoards(transport);
const open = new SvelteSet<string>();
let failed = $state(false);

/** How long a line stays, once the person can see it, before it fades. */
const SHOWN_MS = 30_000;
const going = new SvelteSet<string>();
const timers = new Map<string, ReturnType<typeof setTimeout>>();
let held = $state(false);
/** The window is in front: a decision made while the person was away waits until they are back. */
let looking = $state(document.visibilityState === "visible" && document.hasFocus());
const look = (): void => {
  looking = document.visibilityState === "visible" && document.hasFocus();
};

function leave(key: string): void {
  going.add(key);
  timers.set(
    key,
    setTimeout(() => {
      timers.delete(key);
      going.delete(key);
      onseen([key]);
    }, duration("--dur-3")),
  );
}

$effect(() => {
  const keys = new Set(rows.map((r) => r.key));
  const still = held || !looking;
  for (const [key, timer] of timers)
    if (!keys.has(key) || still) {
      clearTimeout(timer);
      timers.delete(key);
      going.delete(key);
    }
  if (still) return;
  for (const key of keys)
    if (!timers.has(key))
      timers.set(
        key,
        setTimeout(() => leave(key), SHOWN_MS),
      );
});
onDestroy(() => {
  for (const timer of timers.values()) clearTimeout(timer);
});

async function change(row: Decided, option: string): Promise<void> {
  failed = false;
  try {
    await transport.call({ method: "board.post", params: { task: row.task, text: changeNote(row.question, option) } });
    boards.watch(row.task);
    onseen([row.key]);
  } catch {
    failed = true;
  }
}
</script>

<svelte:window onfocus={look} onblur={look} />
<svelte:document onvisibilitychange={look} />

{#if rows.length > 0}
  <section
    aria-label="Decided for you"
    data-testid="coordinator-decided"
    onpointerenter={() => (held = true)}
    onpointerleave={() => (held = false)}
    onfocusin={() => (held = true)}
    onfocusout={(e) => (held = e.currentTarget.contains(e.relatedTarget as Node | null))}
  >
    <ul class="box">
      {#each rows as row (row.key)}
        {@const options = row.choices.options ?? []}
        <li class:going={going.has(row.key)}>
          <div class="row">
            <span class="a" title={row.text}>Decided for you: {options[row.taken]}</span>
            <button
              type="button"
              class="btn quiet sm"
              aria-expanded={open.has(row.key)}
              onclick={() => (open.has(row.key) ? open.delete(row.key) : open.add(row.key))}>Change</button
            >
          </div>
          {#if open.has(row.key)}
            <p class="q">{row.text}</p>
            <div class="others">
              {#each options as option, i (i)}
                {#if i !== row.taken}
                  <button type="button" class="btn sm" onclick={() => void change(row, option)}>{option}</button>
                {/if}
              {/each}
            </div>
          {/if}
        </li>
      {/each}
    </ul>
    {#if failed}<p class="end" role="alert">Could not change it. Try again.</p>{/if}
  </section>
{/if}

<style>
  .box {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    transition: opacity var(--dur-3) var(--ease-out);
  }
  li.going {
    opacity: 0;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
  }
  .a {
    min-width: 0;
    overflow: hidden;
    color: var(--text-2);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .q {
    margin: var(--sp-1) 0 0;
    color: var(--text-2);
    font: var(--t-small);
    overflow-wrap: anywhere;
  }
  .others {
    display: flex;
    flex-wrap: wrap;
    gap: var(--btn-gap);
    margin-top: var(--sp-1);
  }
  .end {
    margin: var(--sp-1) 0 0;
    color: var(--text-2);
    font: var(--t-small);
  }
</style>
