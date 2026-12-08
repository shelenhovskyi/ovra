<script lang="ts">
// The top bar's word about this computer (docs/specs/computer-limits.md):
// nothing while calm. "Memory short" after a minute of it, "Computer busy"
// after two of a busy CPU, "2 wait" when agents waited over a minute, or a
// simulator agents reuse that grew, with Clean right beside it. The word
// opens what takes memory, Turn off idle simulators and Change limits.
import { bytes } from "../agents/resources";
import { announce } from "../kit/announce.svelte";
import { inside } from "../kit/inside";
import Popover from "../kit/Popover.svelte";
import { CoreError } from "../lib/transport";
import { settings as settingsPane } from "../settings/panes.svelte";
import { settingsWindow } from "../settings/window.svelte";
import { useOvra } from "../shell/context";
import { computerState } from "./computer.svelte";

const { transport } = useOvra();
const computer = computerState(transport);
const load = $derived(computer.load);
const waiting = $derived(load ? load.waiting_agents + (load.waits?.length ?? 0) : 0);
const grown = $derived(computer.grown[0]);
const word = $derived.by(() => {
  if (load?.state === "memory_short") return "Memory short";
  if (load?.state === "busy") return "Computer busy";
  if (load?.waiting_long && waiting > 0) return `${waiting} wait`;
  return null;
});
const memory = $derived(load?.memory);
const other = $derived(
  memory ? Math.max(0, memory.total_bytes - memory.available_bytes - memory.simulators_bytes - memory.agents_bytes) : 0,
);

let opened = $state(false);
let anchor = $state<HTMLDivElement>();

function limits(): void {
  opened = false;
  settingsPane.pane = "computer";
  settingsWindow.show();
}

async function idleOff(): Promise<void> {
  try {
    const stopped = await computer.idleOff();
    announce(
      stopped === 0 ? "No idle simulators." : `Turned off ${stopped === 1 ? "1 simulator" : `${stopped} simulators`}.`,
    );
  } catch {
    announce("Could not turn off the simulators.");
  }
}

async function clean(device: string, name: string): Promise<void> {
  try {
    await computer.clean(device);
    announce(`Cleaned ${name}.`);
  } catch (err) {
    announce(err instanceof CoreError ? `${name}: ${err.error.message}` : `Could not clean ${name}.`);
  }
}
</script>

{#if word || grown || opened}
  <div class="anchor" bind:this={anchor}>
    {#if word || !grown}
      <button
        type="button"
        class="btn quiet sm word-button"
        class:warn={load?.state !== "calm"}
        data-testid="computer-word"
        aria-expanded={opened}
        aria-haspopup="dialog"
        onclick={() => (opened = !opened)}><span class="dot" aria-hidden="true"></span><span class="word">{word ?? "Computer"}</span></button
      >
    {:else}
      {@const busy = computer.cleaning.includes(grown.device)}
      <span class="grown" data-testid="computer-grown">
        <button
          type="button"
          class="btn quiet sm"
          aria-expanded={opened}
          aria-haspopup="dialog"
          title="Simulators agents reuse grow as apps keep data. Cleaning erases it: apps, data and sign-ins go."
          onclick={() => (opened = !opened)}
          ><span class="word">{grown.name} grew{grown.bytes !== undefined ? ` to ${bytes(grown.bytes)}` : ""}</span></button
        ><button type="button" class="btn sm" disabled={busy} aria-busy={busy} onclick={() => void clean(grown.device, grown.name)}
          >{busy ? "Cleaning…" : "Clean"}</button
        >
      </span>
    {/if}
    {#if opened}
      <div class="place" {@attach inside}>
        <Popover label="This computer" modal={false} around={anchor} onclose={() => (opened = false)}>
          <div class="body" data-testid="computer-popover">
            {#if memory && memory.total_bytes > 0}
              <section aria-label="Memory">
                <h2>Memory</h2>
                <dl>
                  <dt>Simulators</dt><dd>{bytes(memory.simulators_bytes)}</dd>
                  <dt>Agents</dt><dd>{bytes(memory.agents_bytes)}</dd>
                  <dt>Everything else</dt><dd>{bytes(other)}</dd>
                  <dt>Free</dt><dd>{bytes(memory.available_bytes)}</dd>
                  {#if memory.swap_used_bytes > 0}<dt>Swap</dt><dd>{bytes(memory.swap_used_bytes)} of {bytes(memory.swap_total_bytes)}</dd>{/if}
                </dl>
              </section>
            {/if}
            {#if waiting > 0}
              <p class="line">{waiting === 1 ? "1 agent waits" : `${waiting} agents wait`} for a place.</p>
            {/if}
            <div class="actions">
              <button type="button" class="btn sm" onclick={() => void idleOff()}>Turn off idle simulators</button>
              <button type="button" class="btn quiet sm" onclick={limits}>Change limits…</button>
            </div>
          </div>
        </Popover>
      </div>
    {/if}
  </div>
{/if}

<style>
  .anchor {
    position: relative;
    display: flex;
    min-width: 0;
  }
  .word-button {
    gap: var(--sp-2);
  }
  .dot {
    width: var(--sp-2);
    height: var(--sp-2);
    border-radius: 50%;
    background: var(--text-2);
  }
  .warn .dot {
    background: var(--warn);
  }
  .grown {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
  }
  .place {
    position: absolute;
    z-index: 10;
    top: calc(100% + var(--sp-1));
    left: 0;
    width: calc(var(--sp-12) * 6);
    max-width: calc(100vw - 2 * var(--sp-4));
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: var(--sp-2) var(--sp-3);
  }
  h2 {
    margin: 0;
    color: var(--text-2);
    font: var(--t-caption);
  }
  dl {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: var(--sp-1) var(--sp-3);
    margin: var(--sp-1) 0 0;
    font: var(--t-small);
  }
  dt,
  dd {
    margin: 0;
  }
  dd {
    color: var(--text-2);
    text-align: right;
  }
  .line {
    margin: 0;
    font: var(--t-small);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--btn-gap);
  }
</style>
