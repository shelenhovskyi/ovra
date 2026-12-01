<script lang="ts">
// Settings > Agents: how many agents may work at once in a project, or with
// `research` how many research agents (ADR 0013), which have their own cap.
// The core checks the range and keeps the choice; the field shows what it kept.
import { untrack } from "svelte";
import type { AgentLimit } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";

const { research = false }: { research?: boolean } = $props();
const { transport } = useOvra();
const changed = $derived(research ? "agents.research_limit_changed" : "agents.limit_changed");
const id = $derived(research ? "research-limit" : "agent-limit");

let limit = $state<AgentLimit | null>(null);
let error = $state<string | null>(null);

$effect(() =>
  untrack(() => {
    void load();
    return transport.onEvent((event) => {
      if (event.type === changed) {
        limit = event.data;
        error = null;
      }
    });
  }),
);

async function load(): Promise<void> {
  try {
    limit = research
      ? (await transport.call({ method: "agents.research_limit" })).data
      : (await transport.call({ method: "agents.limit" })).data;
  } catch {
    // A front end without agents has no limit to show.
  }
}

async function save(input: HTMLInputElement): Promise<void> {
  const value = Number(input.value);
  error = null;
  if (!Number.isInteger(value) || input.value.trim() === "") {
    error = limit ? `Choose a whole number from ${limit.min} to ${limit.max}.` : null;
    if (limit) input.value = String(limit.limit);
    return;
  }
  try {
    limit = research
      ? (await transport.call({ method: "agents.set_research_limit", params: { limit: value } })).data
      : (await transport.call({ method: "agents.set_limit", params: { limit: value } })).data;
  } catch (err) {
    error = err instanceof CoreError ? err.error.message : String(err);
  }
  if (limit) input.value = String(limit.limit);
}
</script>

{#if limit}
  <div class="limit" data-testid={id}>
    <label class="field">
      <span>{research ? "Research agents at once" : "Agents at once"}</span>
      <input
        type="number"
        min={limit.min}
        max={limit.max}
        step="1"
        value={limit.limit}
        aria-describedby="{id}-why"
        aria-invalid={error !== null}
        onchange={(e) => void save(e.currentTarget)}
      />
    </label>
    <p class="hint" id="{id}-why">
      {#if research}
        They only read, and use your Claude limits too. 0 turns research off.
      {:else}
      More agents finish sooner but use more of your Claude limits. Extra tasks wait their turn.
      {/if}
    </p>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </div>
{/if}

<style>
  .limit {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    max-width: 480px;
  }
  .field {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }
  .field span {
    min-width: 160px;
  }
  /* A field as in the other panes: a grey capsule, no browser border. */
  .field input {
    box-sizing: border-box;
    width: 80px;
    height: var(--ctl);
    padding: 0 var(--sp-3);
    font: inherit;
    font-variant-numeric: tabular-nums;
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
  }
  @media (forced-colors: active) {
    .field input {
      border: 1px solid ButtonText;
    }
  }
  p {
    margin: 0;
  }
  .hint {
    font: var(--t-small);
    color: var(--text-2);
  }
  .error {
    color: var(--danger);
  }
</style>
