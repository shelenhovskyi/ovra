<script lang="ts">
// A task's agents hung under its row as a branch (owner, 2026-12-08): all of
// them, until the person folds them with the chevron on the task's row; folded,
// only the one open stays (the task's glyph and Needs you say what waits). The fold is
// the person's, per task, and never changes by itself (agent-fold.svelte.ts). The glyph alone says each one's state (the word is in the tooltip
// and read to screen readers). Finished ones step back (owner, 2026-12-08,
// variant D+): no glyph, small grey names, only the latest three, and
// "+N more" shows the rest in place ("Show less" puts them back), so no second
// "N done" fold stands over the project's own.
// A branch row is quieter than a task row, so a press on it may do what the
// person chose in the task's menu: open the agent beside its task (the
// default) or in the centre. The one open beside is outlined, not filled.
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH, type Word } from "../kit/status";
import type { SessionId } from "../lib/protocol";
import { isMenuKey, type MenuAnchor } from "../menu/context-menu.svelte";
import Icon from "../shell/Icon.svelte";
import { agentFold } from "./agent-fold.svelte";
import { branchOf } from "./branch";

let {
  task,
  parts,
  waits,
  selected,
  beside,
  onopen,
  onmenu,
  like = null,
}: {
  /** The task whose agents these are: its fold and its "N done" are kept by its id. */
  task: SessionId;
  parts: readonly { id: SessionId; name: string; word: Word }[];
  /** Something of this agent waits for the person (Needs you). */
  waits: (id: SessionId) => boolean;
  selected: string;
  /** The agent whose conversation the side shows beside its task, if any. */
  beside: SessionId | null;
  onopen: (id: SessionId) => void;
  /** The agent's row menu, from a right click or the menu key. */
  onmenu?: (at: MenuAnchor, id: SessionId) => void;
  /** The task's own state: two or more agents in it fold into one quiet line (round 13, 1A). */
  like?: Word | null;
} = $props();

/** Finished agents shown before "+N more". */
const LATEST = 3;
const doneOpen = $derived(agentFold.doneOpen(task));
const branch = $derived(branchOf(parts, !agentFold.isFolded(task), waits, selected, like));
const alikeOpen = $derived(agentFold.alikeOpen(task));
/** "+3 agents ready for review": the agents that say what their task's row says. */
const alikeWords = $derived.by(() => {
  const n = branch.alike.length;
  const plus = branch.live.length + branch.done.length > 0 ? "+" : "";
  return like ? `${plus}${n} agents ${WORD[like].toLowerCase()}` : `${plus}${n} agents`;
});
const hidden = $derived(Math.max(branch.done.length - LATEST, 0));
const doneShown = $derived(doneOpen || hidden === 0 ? branch.done : branch.done.slice(-LATEST));
</script>

{#if branch.live.length > 0 || branch.alike.length > 0 || branch.done.length > 0}
  <ul class="branch" aria-label="Agents" data-testid="agent-branch">
    {#each branch.live as part (part.id)}{@render row(part)}{/each}
    {#if branch.alike.length > 0}
      {#if alikeOpen}{#each branch.alike as part (part.id)}{@render row(part)}{/each}{/if}
      <li>
        <button
          type="button"
          class="agent more"
          data-row="agents-alike:{task}"
          data-testid="agents-alike"
          tabindex="-1"
          aria-expanded={alikeOpen}
          onclick={() => agentFold.toggleAlike(task)}>{alikeOpen ? "Show less" : alikeWords}</button
        >
      </li>
    {/if}
    {#each doneShown as part (part.id)}{@render row(part, true)}{/each}
    {#if hidden > 0}
      <li>
        <button
          type="button"
          class="agent more"
          data-row="agents-done:{task}"
          tabindex="-1"
          aria-expanded={doneOpen}
          onclick={() => agentFold.toggleDone(task)}>{doneOpen ? "Show less" : `+${hidden} more`}</button
        >
      </li>
    {/if}
  </ul>
{/if}

{#snippet row(part: { id: SessionId; name: string; word: Word }, finished = false)}
  {@const glyph = WORD_GLYPH[part.word]}
  <li>
    <button
      type="button"
      class="agent"
      class:beside={beside === part.id}
      class:finished
      data-row={part.id}
      data-testid="agent-row"
      tabindex="-1"
      aria-current={selected === part.id ? "page" : undefined}
      title="{part.name} · {WORD[part.word]}{beside === part.id ? ' · Open beside' : ''}"
      onclick={() => onopen(part.id)}
      oncontextmenu={(event) => onmenu?.(event, part.id)}
      onkeydown={(event) => {
        if (isMenuKey(event)) onmenu?.(event, part.id);
      }}
      >{#if !finished}<StatusGlyph kind={glyph.kind} still={glyph.still} />{/if}<span class="name">{part.name}</span><span
        class="visually-hidden">, {WORD[part.word]}</span
      >{#if beside === part.id}<span class="mark" aria-hidden="true"><Icon name="panel-right" small /></span>{/if}</button
    >
  </li>
{/snippet}

<style>
  /* The branch hangs from the task's glyph: a thin line down, a short tick to each row. */
  .branch {
    --glyph: 14px;
    --stem: calc(var(--sp-3) + var(--glyph) / 2);
    /* A finished agent's row, and "+N more". */
    --short: calc(var(--ctl-sm) - var(--sp-1));
    position: relative;
    margin: 0 0 var(--sp-1) var(--stem);
    padding: 0 0 0 var(--sp-2);
    list-style: none;
  }
  .branch::before {
    position: absolute;
    inset-block: 0 calc(var(--ctl-sm) / 2);
    inset-inline-start: 0;
    border-inline-start: 1px solid var(--s4);
    content: "";
  }
  li {
    position: relative;
  }
  li::before {
    position: absolute;
    top: calc(var(--ctl-sm) / 2);
    inset-inline-start: calc(-1 * var(--sp-2));
    width: calc(var(--sp-2) - 2px);
    border-top: 1px solid var(--s4);
    content: "";
  }
  .agent {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    width: 100%;
    min-height: var(--ctl-sm);
    padding: 0 var(--sp-2);
    color: var(--text-2);
    font-size: var(--fs-ui-sm);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .agent > :global([data-status]) {
    scale: 0.86;
  }
  .agent:hover {
    color: var(--text);
    background: var(--hover);
  }
  /* In the centre (the person chose "in the middle"): the open fill, as a task row's. */
  .agent[aria-current="page"],
  .agent[aria-current="page"]:hover {
    color: var(--text);
    background: var(--sel);
  }
  /* Open beside its task: an outline and the side's mark, never the fill the centre's row has. */
  .agent.beside {
    color: var(--text);
    box-shadow: inset 0 0 0 1px var(--s4);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .mark {
    display: flex;
    flex: none;
    color: var(--text-2);
  }
  /* Finished, and "+N more": no glyph, small grey names on shorter rows, lined up with the names above. */
  .finished,
  .more {
    min-height: var(--short);
    padding-inline-start: calc(var(--sp-2) * 2 + var(--glyph));
    color: var(--text-2);
    font: var(--t-caption);
    font-weight: 400;
  }
  li:has(> .finished)::before,
  li:has(> .more)::before {
    top: calc(var(--short) / 2);
  }
  .more {
    width: auto;
    color: var(--accent);
  }
  @media (prefers-reduced-motion: no-preference) {
    .agent {
      transition: background-color var(--dur-1);
    }
  }
  @media (forced-colors: active) {
    .agent.beside,
    .agent[aria-current="page"] {
      outline: 1px solid Highlight;
      outline-offset: -1px;
    }
  }
</style>
