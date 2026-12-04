<script lang="ts">
// An answer that lists numbered items: the person ticks some and one press
// gives each its own agent in its own copy, so they run side by side and
// come back one by one in Reviews. Beyond the agent limit they wait their
// turn. Nothing starts without the press.
import { tick } from "svelte";
import Icon from "../shell/Icon.svelte";
import { headline, type ListItem, numbersText } from "./items";

let {
  items,
  free,
  why,
  started,
  auto = false,
  onstart,
  onundo,
  onask,
}: {
  items: ListItem[];
  /** Places free under the agent limit now; undefined while unknown. */
  free: number | undefined;
  /** Why the items cannot be started now, or null when they can. */
  why: string | null;
  /** The numbers already started from this answer, or null. */
  started: number[] | null;
  /** The started items started by themselves (Ready to start the person agreed to). */
  auto?: boolean;
  onstart: (ns: number[]) => void;
  /** Stops what started from this answer and offers the items again; absent once it cannot. */
  onundo?: () => void;
  /** Puts the items in the reply box, so a question about them reaches the agent with them. */
  onask?: (quote: string) => void;
} = $props();

let picked = $state<number[]>([]);
/** Items whose details are open. */
let open = $state<number[]>([]);
const lines = $derived(items.map((item) => ({ item, ...headline(item) })));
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
/** What Start starts: the ticked items, or all of them while none is ticked. */
const chosen = $derived(ordered.length > 0 ? ordered : items.map((i) => i.n));
const all = $derived(chosen.length === items.length);

function toggle(n: number): void {
  picked = picked.includes(n) ? picked.filter((p) => p !== n) : [...picked, n];
}
/** The card as the agent reads it: it only sees its own answer, not this card. */
function quote(): string {
  const list = lines.map(({ item, head }) => `${item.n}. ${head}`).join("\n");
  return `About the items of your last answer that I can start as separate tasks:\n${list}\n\n`;
}
/** `text` cut to about `max` characters: at a comma when there is one, else at a word, with "…". */
function clip(text: string, max = 60): string {
  if (text.length <= max) return text;
  const comma = text.lastIndexOf(", ", max);
  if (comma >= max / 2) return text.slice(0, comma);
  const space = text.lastIndexOf(" ", max);
  return `${text.slice(0, space > 0 ? space : max)}…`;
}
/** "Started “Fix the pin” as its own task." for what the person had agreed to already. */
function startedByItself(ns: number[]): string {
  const one = ns.length === 1 ? lines.find((l) => l.item.n === ns[0]) : undefined;
  return one ? `Started “${clip(one.head)}” as its own task.` : `Started items ${numbersText(ns)} as separate tasks.`;
}
function fold(n: number): void {
  open = open.includes(n) ? open.filter((p) => p !== n) : [...open, n];
}

const waits = $derived(free === undefined ? 0 : Math.max(0, chosen.length - free));
const line = $derived(
  started
    ? auto
      ? startedByItself(started)
      : `Started ${started.length === 1 ? "item" : "items"} ${numbersText(started)}, each with its own agent. Their changes come to Reviews.`
    : (why ??
        (waits > 0
          ? `${chosen.length - waits} start now, ${waits} ${waits === 1 ? "waits" : "wait"} for a free agent.`
          : "Each gets its own agent and copy of the project.")),
);
</script>

<section
  bind:this={box}
  class="items"
  class:done={started !== null}
  aria-labelledby={started ? undefined : "agent-items-heading"}
  aria-label={started ? "Started items" : undefined}
  data-testid="agent-items"
>
  {#if !started}<h4 id="agent-items-heading">{items.length === 1 ? "Start this as its own task?" : "Start these as separate tasks?"}</h4>{/if}
  {#if !started}
    <ul aria-labelledby="agent-items-heading">
      {#each lines as { item, head, more } (item.n)}
        <li>
          <div class="item">
            <label>
              <input type="checkbox" checked={picked.includes(item.n)} onchange={() => toggle(item.n)} />
              <span class="n">{item.n}.</span>
              <span class="title">{head}</span>
            </label>
            {#if more}
              <button
                class="btn quiet icon sm"
                type="button"
                aria-label={open.includes(item.n) ? `Hide details of item ${item.n}` : `Details of item ${item.n}`}
                aria-expanded={open.includes(item.n)}
                onclick={() => fold(item.n)}
                ><span class="chev" class:down={open.includes(item.n)}><Icon name="chevron-right" small /></span></button
              >
            {/if}
          </div>
          {#if more && open.includes(item.n)}<p class="more">{more}</p>{/if}
        </li>
      {/each}
    </ul>
  {/if}
  <div class="row">
    <span class="line" data-testid="agent-items-line">{line}</span>
    {#if started && onundo}
      <button class="btn quiet sm" type="button" data-testid="agent-items-undo" onclick={onundo}>Undo</button>
    {/if}
    {#if !started && onask}
      <button class="btn quiet sm" type="button" data-testid="agent-items-ask" onclick={() => onask(quote())}>Ask about these</button>
    {/if}
    {#if !started}
      <button
        class="btn sm primary"
        type="button"
        bind:this={start}
        data-testid="agent-items-start"
        disabled={why !== null}
        onclick={() => onstart(chosen)}>{all ? (items.length === 1 ? "Start" : "Start all") : `Start ${numbersText(chosen)}`}</button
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
  /* What started is one line under the answer, not a card. */
  .items.done {
    padding: 0;
    background: none;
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
  /* A row sits --sp-2 inside the card, so its corners are the card's
     radius less that inset (concentric), not a capsule. */
  .item {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
    border-radius: var(--r-md);
  }
  .item:hover {
    background: var(--s3);
  }
  /* The whole row but the details button is the target: one line, the item's first sentence. */
  label {
    flex: 1;
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
    padding: var(--sp-2);
    font: var(--t-small);
    cursor: pointer;
  }
  input {
    flex: none;
    width: 16px;
    height: 16px;
    margin: 0;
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
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .item > button {
    flex: none;
    margin-right: var(--sp-1);
    color: var(--text-2);
  }
  .chev {
    display: inline-flex;
  }
  .chev.down {
    transform: rotate(90deg);
  }
  /* The rest of the item, under its title. */
  .more {
    margin: 0 0 var(--sp-2);
    padding: 0 var(--sp-3) 0 calc(var(--sp-2) + var(--sp-4) + var(--sp-2) + 2ch + var(--sp-2));
    color: var(--text-2);
    font: var(--t-small);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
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
