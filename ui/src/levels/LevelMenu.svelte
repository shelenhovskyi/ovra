<script lang="ts">
// The menu of a task's model, effort and context (docs/specs/model-effort.md):
// who chose them and why first, then the three choices. A choice applies at
// once to the whole task (no confirmation: it can be changed back) and stays:
// the Coordinator no longer picks for the task's parts.

import { agentPrefs } from "../agents/prefs.svelte";
import type { AgentContext, AgentEffort, AgentModel, Level, SessionInfo } from "../lib/protocol";
import { EFFORTS, MODELS } from "./rule";
import { CONTEXT_NAMES, contextLine, EFFORT_NAMES, levelOf, levelWord, MODEL_NAMES, whyLine } from "./words";

let {
  session,
  parts,
  auto,
  onchoose,
  oncompact,
}: {
  session: SessionInfo;
  /** A split task's parts, with their own levels while the Coordinator picks. */
  parts: readonly SessionInfo[];
  auto: boolean;
  onchoose: (level: Level) => void;
  /** Asks the agent to summarize the conversation now (`/compact`); left out where it cannot. */
  oncompact?: () => void;
} = $props();

/** How full the context is: a usage display, so only with usage displays on in Settings. */
const used = $derived(agentPrefs.showResources ? contextLine(session.usage) : null);

const level = $derived(levelOf(session));
const longOk = $derived(level.model === "opus" || level.model === "sonnet");

function choose(change: Partial<Record<keyof Level, string | undefined>>): void {
  const next: Level = { ...level, ...(change as Level) };
  for (const key of ["model", "effort", "context"] as const) if (next[key] === undefined) delete next[key];
  if (next.context === "auto") delete next.context;
  // A long context needs Opus or Sonnet.
  if (next.context === "long" && next.model !== "opus" && next.model !== "sonnet") delete next.context;
  onchoose(next);
}

const models: { id: AgentModel | undefined; name: string }[] = [
  { id: undefined, name: "Default" },
  ...MODELS.map((m) => ({ id: m, name: MODEL_NAMES[m] })),
];
const efforts: { id: AgentEffort | undefined; name: string }[] = [
  { id: undefined, name: "Default" },
  ...EFFORTS.map((e) => ({ id: e, name: EFFORT_NAMES[e] })),
];
const contexts: AgentContext[] = ["auto", "long", "compact_early"];
</script>

<div class="menu" data-testid="level-menu">
  <p class="why" data-testid="level-why">
    {#if auto}The Coordinator picks for each part.{:else}{whyLine(session.pick)}{/if}
  </p>
  {#if auto}
    <ul class="parts" aria-label="Parts">
      {#each parts as part (part.id)}
        <li title={whyLine(part.pick)}>
          <span class="part">{part.title}</span><span class="word">{levelWord(levelOf(part))}</span>
        </li>
      {/each}
    </ul>
  {/if}
  <div class="group" role="radiogroup" aria-label="Model">
    <span class="label">Model</span>
    {#each models as m (m.name)}
      <button
        type="button"
        role="radio"
        class="seg"
        aria-checked={!auto && level.model === m.id}
        onclick={() => choose({ model: m.id })}>{m.name}</button
      >
    {/each}
  </div>
  <div class="group" role="radiogroup" aria-label="Effort">
    <span class="label">Effort</span>
    {#each efforts as e (e.name)}
      <button
        type="button"
        role="radio"
        class="seg"
        aria-checked={!auto && level.effort === e.id}
        onclick={() => choose({ effort: e.id })}>{e.name}</button
      >
    {/each}
  </div>
  <div class="group" role="radiogroup" aria-label="Context">
    <span class="label">Context</span>
    {#each contexts as c (c)}
      <button
        type="button"
        role="radio"
        class="seg"
        aria-checked={!auto && (level.context ?? "auto") === c}
        disabled={c === "long" && !longOk}
        title={c === "long" && !longOk ? "Needs Opus or Sonnet" : undefined}
        onclick={() => choose({ context: c })}>{CONTEXT_NAMES[c]}</button
      >
    {/each}
  </div>
  {#if used}
    <p class="used" data-testid="level-context">
      <span>{used}</span>
      {#if oncompact}
        <button
          type="button"
          class="btn sm"
          disabled={session.status.state !== "idle"}
          title={session.status.state === "idle" ? "Summarize the conversation now to make room" : "Waits for this step"}
          onclick={oncompact}>Compact now</button
        >
      {/if}
    </p>
  {/if}
  <p class="foot">A change starts with the next message and stays for this task.</p>
</div>

<style>
  .menu {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
    min-width: 0;
    padding: var(--sp-1);
  }
  .used {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-3);
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .why,
  .foot {
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .parts {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
    font: var(--t-small);
  }
  .parts li {
    display: flex;
    justify-content: space-between;
    gap: var(--sp-3);
    min-width: 0;
  }
  .part {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .word {
    flex: none;
    color: var(--text-2);
  }
  .group {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-1);
  }
  .label {
    width: 100%;
    color: var(--text-2);
    font: var(--t-caption);
  }
  .seg {
    padding: var(--sp-1) var(--sp-3);
    border: 0;
    border-radius: 999px;
    background: var(--btn);
    color: var(--text);
    font: var(--t-small);
    cursor: pointer;
  }
  .seg:hover:not(:disabled) {
    background: var(--btn-h);
  }
  .seg[aria-checked="true"] {
    background: var(--accent);
    color: var(--accent-ink);
  }
  .seg:disabled {
    color: var(--text-3);
    cursor: default;
  }
</style>
