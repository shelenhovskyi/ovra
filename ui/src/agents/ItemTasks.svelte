<script lang="ts">
// An answer that lists numbered items: the person ticks some and one press
// gives each its own agent in its own copy, so they run side by side and
// come back one by one in Reviews. Beyond the agent limit they wait their
// turn. Nothing starts without the press.
import { tick } from "svelte";
import { type ListItem, numbersText } from "./items";

let {
  items,
  free,
  why,
  started,
  onstart,
}: {
  items: ListItem[];
  /** Places free under the agent limit now; undefined while unknown. */
  free: number | undefined;
  /** Why the items cannot be started now, or null when they can. */
  why: string | null;
  /** The numbers already started from this answer, or null. */
  started: number[] | null;
  onstart: (ns: number[]) => void;
} = $props();

let picked = $state<number[]>([]);
let box = $state<HTMLElement>();
let start = $state<HTMLButtonElement>();

/** "Start as tasks" on a report: every item ticked, in view, and the Start button ready to press. */
export function pickAll(): void {
  picked = items.map((i) => i.n);
  box?.scrollIntoView({ block: "nearest" });
  // The button is enabled once the ticks show.
  void tick().then(() => start?.focus());
}
const ordered = $derived(items.map((i) => i.n).filter((n) => picked.includes(n)));

function toggle(n: number): void {
  picked = picked.includes(n) ? picked.filter((p) => p !== n) : [...picked, n];
}

const waits = $derived(free === undefined ? 0 : Math.max(0, ordered.length - free));
const line = $derived(
  started
    ? `Started ${started.length === 1 ? "item" : "items"} ${numbersText(started)}, each with its own agent. Their changes come to Reviews.`
    : (why ??
        (waits > 0
          ? `${ordered.length - waits} start now, ${waits} ${waits === 1 ? "waits" : "wait"} for a free agent.`
          : ordered.length === 0
            ? "Tick the items to start. Each gets its own agent and copy of the project."
            : "Each picked item gets its own agent and a separate copy of the project.")),
);
</script>

<section bind:this={box} class="items" aria-labelledby="agent-items-heading" data-testid="agent-items">
  <h4 id="agent-items-heading">Start items as separate tasks</h4>
  {#if !started}
    <ul aria-labelledby="agent-items-heading">
      {#each items as item (item.n)}
        <li>
          <label title={item.title}>
            <input type="checkbox" checked={picked.includes(item.n)} onchange={() => toggle(item.n)} />
            <span class="n">{item.n}.</span>
            <span class="title">{item.title}</span>
          </label>
        </li>
      {/each}
    </ul>
  {/if}
  <div class="row">
    <span class="line" data-testid="agent-items-line">{line}</span>
    {#if !started}
      <button
        class="btn sm"
        type="button"
        bind:this={start}
        data-testid="agent-items-start"
        disabled={ordered.length === 0 || why !== null}
        onclick={() => onstart(ordered)}>{ordered.length === 0 ? "Start" : `Start ${numbersText(ordered)}`}</button
      >
    {/if}
  </div>
</section>

<style>
  /* Under the answer it comes from, as a card of the conversation. */
  .items {
    padding: var(--sp-4) var(--sp-4);
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    background: var(--s2);
    border-radius: var(--r-lg);
  }
  h4 {
    margin: 0;
    font-size: var(--fs-ui);
    font-weight: 600;
  }
  ul {
    list-style: none;
    margin: 0 calc(-1 * var(--sp-2));
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  /* The whole item is the target; its first lines show, the rest is in the answer above. */
  label {
    display: flex;
    align-items: flex-start;
    gap: var(--sp-2);
    min-width: 0;
    padding: var(--sp-2) var(--sp-2);
    line-height: 20px;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  label:hover {
    background: var(--s3);
  }
  input {
    flex: none;
    margin: var(--sp-1) 0 0;
  }
  .n {
    flex: none;
    min-width: 2ch;
    color: var(--text-2);
    font-variant-numeric: tabular-nums;
  }
  .title {
    min-width: 0;
    overflow: hidden;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--sp-2) var(--sp-3);
  }
  .line {
    flex: 1 1 240px;
    color: var(--text-2);
    font: var(--t-small);
  }
</style>
