<script lang="ts">
// The branch menu: find a branch, switch to it, or create one. Errors (an
// agent writes the checkout, changes would be overwritten, a bad name) stay
// in the menu, next to what was pressed. Task copies' own branches (`ovra/…`)
// wait folded at the bottom; a search looks in them too.
// Up, Down, Home and End move between rows; typing on one goes to the
// filter field above them, where Enter switches to the first match.

import { onMount, tick } from "svelte";
import { scrollEnd } from "../kit/scroll-end";
import Icon from "../shell/Icon.svelte";
import type { BranchSource } from "./chooser.svelte";
import { branchNameProblem } from "./model.svelte";

let {
  source,
  id,
  anchor,
  onclose,
  creating = $bindable(false),
  place = "",
}: {
  source: BranchSource;
  id: string;
  /** The button that opened it: a press there is not outside, and the focus goes back to it. */
  anchor: HTMLElement | undefined;
  onclose: () => void;
  creating?: boolean;
  /** Inline placement; without it the menu hangs under its parent. */
  place?: string;
} = $props();

/** Branches Ovra made for task copies. */
const COPY = "ovra/";

let name = $state("");
let filter = $state("");
let copiesOpen = $state(false);
let menu = $state<HTMLElement>();

const matching = $derived(
  (source.branches ?? []).filter((b) => b.name.toLowerCase().includes(filter.trim().toLowerCase())),
);
const isCopy = (b: { name: string; current: boolean }) => b.name.startsWith(COPY) && !b.current;
const mine = $derived(matching.filter((b) => !isCopy(b)));
const copies = $derived(matching.filter(isCopy));
const allCopies = $derived((source.branches ?? []).filter(isCopy).length);
const showCopies = $derived(copiesOpen || filter.trim() !== "");
const shown = $derived(showCopies ? [...mine, ...copies] : mine);

const focusCurrent = () =>
  (menu?.querySelector<HTMLElement>("[aria-current='true']") ?? menu?.querySelector<HTMLElement>("button"))?.focus();

onMount(() => {
  if (source.error?.scope === "branch") source.error = null;
  void source.loadBranches().then(async () => {
    await tick();
    if (!creating) focusCurrent();
  });
});

/** Opened on a new branch's name, or asked for one while open. */
$effect(() => {
  if (!creating) return;
  name = "";
  void tick().then(() => menu?.querySelector<HTMLInputElement>("form input")?.focus());
});

/** For "Git: switch branch…" while the menu is open already. */
export function focus(): void {
  focusCurrent();
}

async function close(): Promise<void> {
  onclose();
  await tick();
  anchor?.focus();
}

async function switchTo(branch: string, current: boolean): Promise<void> {
  if (current) return close();
  if (!source.busy && (await source.switchTo(branch))) await close();
}

async function cancelCreate(): Promise<void> {
  creating = false;
  await tick();
  menu?.querySelector<HTMLElement>(".new")?.focus();
}

const problem = $derived(name.trim() ? branchNameProblem(name.trim()) : null);

async function create(event: SubmitEvent): Promise<void> {
  event.preventDefault();
  const wanted = name.trim();
  if (!wanted || source.busy) return;
  // The reason is under the field already, and the field names it.
  if (problem) menu?.querySelector<HTMLInputElement>("form input")?.focus();
  else if (await source.createBranch(wanted)) await close();
}

// A press outside the menu (and its button) closes it, as other popovers do.
$effect(() => {
  const outside = (event: PointerEvent) => {
    const target = event.target as Node | null;
    if (!menu?.contains(target) && !anchor?.contains(target)) onclose();
  };
  document.addEventListener("pointerdown", outside, true);
  return () => document.removeEventListener("pointerdown", outside, true);
});

function onkeydown(event: KeyboardEvent): void {
  if (event.code !== "Escape") return;
  event.preventDefault();
  event.stopPropagation();
  // Escape in a filled filter clears it first.
  if (event.target instanceof HTMLInputElement && event.target.dataset.filter !== undefined && filter) filter = "";
  else void close();
}

const rows = () => [...(menu?.querySelectorAll<HTMLElement>("[data-row]") ?? [])];

/** Arrows, Home and End on a row; a typed letter goes on in the filter. */
function onrowkeydown(event: KeyboardEvent): void {
  if (event.ctrlKey || event.metaKey || event.altKey) return;
  const all = rows();
  const i = all.indexOf(event.currentTarget as HTMLElement);
  const last = all.length - 1;
  const to = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: last }[event.code];
  if (to !== undefined) {
    event.preventDefault();
    if (to < 0) menu?.querySelector<HTMLElement>("[data-filter]")?.focus();
    else all[Math.min(to, last)]?.focus();
  } else if (event.key.length === 1 && event.key !== " ") {
    event.preventDefault();
    filter += event.key;
    menu?.querySelector<HTMLElement>("[data-filter]")?.focus();
  }
}

function onfilterkeydown(event: KeyboardEvent): void {
  const first = shown[0];
  if (event.code === "ArrowDown") {
    event.preventDefault();
    rows()[0]?.focus();
  } else if (event.code === "Enter" && first) {
    event.preventDefault();
    void switchTo(first.name, first.current);
  }
}
</script>

{#snippet row(branch: { name: string; current: boolean; commit: { summary: string } | null })}
  <li>
    <button
      type="button"
      data-row
      onkeydown={onrowkeydown}
      title={branch.commit ? `${branch.name}: ${branch.commit.summary}` : branch.name}
      aria-current={branch.current}
      aria-disabled={source.busy}
      onclick={() => switchTo(branch.name, branch.current)}
    >
      <span class="label">{branch.name}</span>
      {#if branch.current}<span class="tag">(current)</span>{/if}
    </button>
  </li>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="menu" {id} role="group" aria-label="Branches" style={place} bind:this={menu} {onkeydown}>
  {#if source.branches === null}
    <p class="hint">Loading branches…</p>
  {:else}
    <label class="filter">
      <span class="visually-hidden">Filter branches</span>
      <input
        type="text"
        placeholder="Find a branch"
        data-filter
        spellcheck="false" autocorrect="off"
        autocomplete="off"
        bind:value={filter}
        onkeydown={onfilterkeydown}
      />
    </label>
    <p class="hint" role="status" data-testid="git-branch-matches">
      {#if filter.trim()}
        {shown.length === 0
          ? "No branch matches."
          : `${shown.length} of ${source.branches.length} branches. Enter switches to ${shown[0]?.name}.`}
      {/if}
    </p>
    <ul {@attach scrollEnd}>
      {#each mine as branch (branch.name)}{@render row(branch)}{/each}
      {#if allCopies > 0 && !filter.trim()}
        <li class="group">
          <button
            type="button"
            data-row
            data-testid="git-branch-copies"
            aria-expanded={copiesOpen}
            onkeydown={onrowkeydown}
            onclick={() => (copiesOpen = !copiesOpen)}
          >
            <span class="label">Task copies</span>
            <span class="tag">{allCopies}</span>
            <span class="fold" class:open={copiesOpen}><Icon name="chevron" small /></span>
          </button>
        </li>
      {/if}
      {#if showCopies}
        {#each copies as branch (branch.name)}{@render row(branch)}{/each}
      {/if}
    </ul>
  {/if}
  {#if creating}
    <form onsubmit={create}>
      <label>
        New branch name
        <input
          type="text"
          spellcheck="false" autocorrect="off"
          autocomplete="off"
          aria-invalid={!!problem}
          aria-describedby={problem ? `${id}-name-problem` : undefined}
          bind:value={name}
        />
      </label>
      {#if problem}
        <p class="hint" id={`${id}-name-problem`} data-testid="git-branch-name-problem">{problem}</p>
      {/if}
      <div class="buttons">
        <button class="btn quiet sm" type="button" onclick={cancelCreate}>Cancel</button>
        <button class="btn primary sm" type="submit" aria-disabled={!name.trim() || !!problem || source.busy}
          >Create and switch</button
        >
      </div>
    </form>
  {:else}
    <button type="button" class="new" onclick={() => (creating = true)}><Icon name="plus" small />New branch…</button>
  {/if}
  {#if source.error?.scope === "branch"}
    <p class="error" role="alert" data-testid="git-branch-error">{source.error.message}</p>
  {/if}
</div>

<style>
  button {
    font: inherit;
    color: var(--text);
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  button:hover {
    background: var(--s3);
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  button[aria-disabled="true"] {
    opacity: 0.6;
    cursor: default;
  }
  li button {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
    width: 100%;
    min-width: 0;
    padding: var(--sp-1) var(--sp-2);
    text-align: left;
  }
  .group {
    margin-top: var(--sp-1);
    padding-top: var(--sp-1);
    border-top: 1px solid var(--separator);
  }
  .group button {
    color: var(--text-2);
  }
  .fold {
    display: inline-flex;
    margin-inline-start: auto;
    transform: rotate(-90deg);
  }
  .fold.open {
    transform: none;
  }
  .label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* Over the page, under its button: opening it moves nothing. */
  .menu {
    position: absolute;
    top: calc(100% + 4px);
    left: 0;
    z-index: 20;
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    width: max(100%, 240px);
    max-height: min(26em, 70vh);
    padding: var(--sp-2);
    background: var(--s4);
    border-radius: var(--r-lg);
    box-shadow: var(--card-shadow);
  }
  ul {
    flex: 1 1 auto;
    min-height: 3em;
    margin: 0;
    padding: 0 0 var(--end-room, 0px);
    overflow-y: auto;
    list-style: none;
  }
  .tag {
    flex: none;
    color: var(--text-2);
  }
  .filter {
    margin-bottom: 2px;
  }
  label {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  input {
    box-sizing: border-box;
    width: 100%;
    padding: var(--sp-1) var(--sp-2);
    font: inherit;
    color: var(--text);
    background: var(--s3);
    border: 1px solid transparent;
    border-radius: var(--r-control);
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--btn-gap);
    margin-top: var(--sp-1);
  }
  /* Its own row under a line, never over the list. */
  .new {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--sp-2);
    margin-top: var(--sp-1);
    padding: var(--sp-2);
    border-top: 1px solid var(--separator);
    border-radius: 0;
    text-align: left;
  }
  form {
    flex: none;
    margin-top: var(--sp-1);
    padding-top: var(--sp-2);
    border-top: 1px solid var(--separator);
  }
  .hint,
  .error {
    margin: var(--sp-1) 0 0;
    font-size: var(--fs-ui);
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
  .error {
    color: var(--danger);
  }
  .hint:empty {
    margin: 0;
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  @media (forced-colors: active) {
    .menu {
      border: 1px solid CanvasText;
    }
  }
</style>
