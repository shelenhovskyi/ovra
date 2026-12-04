<script lang="ts">
// The plan's usage windows at the top of the run settings: a bar each, how much
// is used and when it resets, as of the last answer. Shown because the person
// opened the panel; the standing word near a limit stays opt-in (Extras).
import { untrack } from "svelte";
import type { SessionId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { planUsageNow } from "./plan.svelte";
import { resetWord } from "./usage";

let { session }: { session?: SessionId } = $props();

const { transport } = useOvra();

/** From here a bar turns amber, as the task's word does. */
const WARN = 80;

let asked = $state(false);

$effect(() =>
  untrack(() => {
    void planUsageNow.ask(transport, session).finally(() => (asked = true));
  }),
);

const at = $derived(planUsageNow.at === null ? null : resetWord(planUsageNow.at, planUsageNow.at));
</script>

<section class="plan" aria-label="Plan use" data-testid="plan-meters">
  {#if planUsageNow.windows && planUsageNow.windows.length > 0}
    {#each planUsageNow.windows as w (w.name)}
      <div class="use" class:hot={w.used_percent >= WARN}>
        <span>{w.name}</span>
        <span class="r"
          >{w.used_percent}%{#if w.resets_at_ms !== undefined}&nbsp;· resets {resetWord(w.resets_at_ms)}{/if}</span
        >
        <span
          class="meter"
          role="meter"
          aria-label={w.name}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={w.used_percent}><i style:width="{w.used_percent}%"></i></span
        >
      </div>
    {/each}
    {#if at}<p class="asof">As of {at}</p>{/if}
  {:else if planUsageNow.windows}
    <p class="asof">This account has no plan limits.</p>
  {:else if asked}
    <p class="asof">Plan use shows while a Claude task runs.</p>
  {:else}
    <p class="asof">Checking plan use…</p>
  {/if}
</section>

<style>
  .plan {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .use {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: var(--sp-1) var(--sp-3);
    font: var(--t-small);
  }
  .r {
    color: var(--text-2);
    white-space: nowrap;
  }
  .meter {
    grid-column: 1 / -1;
    height: 6px;
    overflow: hidden;
    background: var(--btn);
    border-radius: var(--r-pill);
  }
  .meter i {
    display: block;
    height: 100%;
    background: var(--accent);
    border-radius: var(--r-pill);
  }
  .hot .meter i {
    background: var(--warn);
  }
  .asof {
    margin: 0;
    color: var(--text-2);
    font: var(--t-caption);
  }
  @media (forced-colors: active) {
    .meter {
      border: 1px solid CanvasText;
    }
    .meter i {
      background: Highlight;
    }
  }
</style>
