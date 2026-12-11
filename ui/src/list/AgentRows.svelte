<script lang="ts">
// A task's agents hung under its row as a branch (owner, 2026-12-08): all of
// them, until the person folds them with the chevron on the task's row; folded,
// only the one open stays (the task's glyph and Needs you say what waits). The fold is
// the person's, per task, and never changes by itself (agent-fold.svelte.ts). The glyph alone says each one's state (the word is in the tooltip
// and read to screen readers). A queued agent has not started: its row is drawn faint with a dashed tick, and
// its tooltip says why it waits (owner, 2026-12-10). Finished ones step back (owner, 2026-12-08,
// variant D+): no glyph, small grey names, only the latest three, and
// "+N more" shows the rest in place ("Show less" puts them back), so no second
// "N done" fold stands over the project's own.
// A press on a branch row opens the agent in the centre (owner, 2026-12-09:
// never beside its task), its header's chevron back to the task.
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH, type Word } from "../kit/status";
import type { ProjectId, SessionId } from "../lib/protocol";
import { isMenuKey, type MenuAnchor } from "../menu/context-menu.svelte";
import Icon from "../shell/Icon.svelte";
import ProjectMark from "../shell/ProjectMark.svelte";
import { agentFold } from "./agent-fold.svelte";
import { agentTitle, branchOf, type AgentPart as Part } from "./branch";
import { marked } from "./filter";

let {
  task,
  parts,
  waits,
  selected,
  onopen,
  onmenu,
  like = null,
  find = "",
  projectName = () => "",
}: {
  /** The task whose agents these are: its fold and its "N done" are kept by its id. */
  task: SessionId;
  parts: readonly Part[];
  /** Something of this agent waits for the person (Needs you). */
  waits: (id: SessionId) => boolean;
  selected: string;
  onopen: (id: SessionId) => void;
  /** The agent's row menu, from a right click or the menu key. */
  onmenu?: (at: MenuAnchor, id: SessionId) => void;
  /** The task's own state: a very large team's agents in it fold into one quiet line (round 13, 1A; `branchOf`). */
  like?: Word | null;
  /** The panel's filter words, marked in the names. */
  find?: string;
  /** A project's name, for an agent working in another one ("in <project>"). */
  projectName?: (id: ProjectId) => string;
} = $props();

/** The branch's colour says its state (owner's design, R1): warm for what waits, the accent for work and results. */
function tone(part: Part): string {
  const kind = WORD_GLYPH[part.word].kind;
  if (kind === "needs-you" || kind === "asks" || waits(part.id)) return "waits";
  if (kind === "failed") return "failed";
  if (part.word === "queued" || kind === "done" || kind === "stopped" || kind === "discarded") return "";
  return "on";
}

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

{#snippet row(part: Part, finished = false)}
  {@const glyph = WORD_GLYPH[part.word]}
  {@const away = part.elsewhere ? projectName(part.elsewhere) : ""}
  <li class:queued={part.word === "queued"} data-tone={finished ? "" : tone(part)}>
    <button
      type="button"
      class="agent"
      class:finished
      data-row={part.id}
      data-testid="agent-row"
      tabindex="-1"
      aria-current={selected === part.id ? "page" : undefined}
      title={away ? `${agentTitle(part)} · in ${away}` : agentTitle(part)}
      onclick={() => onopen(part.id)}
      oncontextmenu={(event) => onmenu?.(event, part.id)}
      onkeydown={(event) => {
        if (isMenuKey(event)) onmenu?.(event, part.id);
      }}
      >{#if !finished}<StatusGlyph kind={glyph.kind} still={glyph.still} />{/if}{#if part.elsewhere}<!-- Runs in another
        project (owner's design, R1): its mark before the name, ↗ after; a press opens it there. --><ProjectMark
          project={{ id: part.elsewhere, name: away, root: "", last_opened_ms: null, trusted: false }}
          small
        />{/if}<span class="name"
        >{#if marked(part.name, find)}{@const m = marked(part.name, find)}{m?.before}<mark>{m?.hit}</mark
          >{m?.after}{:else}{part.name}{/if}</span
      >{#if part.elsewhere}<span class="away" aria-hidden="true"
          ><Icon name="external" small /></span
        >{/if}<span class="visually-hidden"
        >{away ? `, in ${away}` : ""}, {part.word === "queued" && part.why ? `${WORD[part.word]}. ${part.why}` : WORD[part.word]}</span
      ></button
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
  /* Each agent leaves the stem in a curve, as a git branch does, in its state's colour (owner's design,
     R1); the glyph at its end is the node. Grey for queued and finished ones. */
  li {
    --tone: var(--s4);
  }
  li[data-tone="on"] {
    --tone: color-mix(in srgb, var(--accent) 70%, var(--s4));
  }
  li[data-tone="waits"] {
    --tone: color-mix(in srgb, var(--waits-fill) 75%, var(--s4));
  }
  li[data-tone="failed"] {
    --tone: color-mix(in srgb, var(--danger) 70%, var(--s4));
  }
  li::before {
    position: absolute;
    top: calc(var(--ctl-sm) / 2 - var(--sp-2));
    inset-inline-start: calc(-1 * var(--sp-2));
    width: calc(var(--sp-2) - 2px);
    height: var(--sp-2);
    border-inline-start: 1.5px solid var(--tone);
    border-bottom: 1.5px solid var(--tone);
    border-end-start-radius: var(--sp-2);
    content: "";
  }
  .away {
    display: inline-flex;
    flex: none;
    color: var(--text-3);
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
  /* In the centre: the open fill, as a task row's. */
  .agent[aria-current="page"],
  .agent[aria-current="page"]:hover {
    color: var(--text);
    background: var(--sel);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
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
    top: calc(var(--short) / 2 - var(--sp-2));
  }
  /* Queued: not started yet, so it steps back from the agents that work; a dashed tick, a faint name. */
  .queued::before {
    border-style: dashed;
  }
  .queued > .agent:not(:hover, [aria-current="page"]) {
    color: var(--text-3);
  }
  .queued > .agent > :global([data-status]) {
    opacity: 0.6;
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
    .agent[aria-current="page"] {
      outline: 1px solid Highlight;
      outline-offset: -1px;
    }
  }
  mark {
    color: inherit;
    background: color-mix(in srgb, var(--warn) 30%, transparent);
    border-radius: 2px;
  }
</style>
