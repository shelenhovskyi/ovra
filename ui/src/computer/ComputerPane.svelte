<script lang="ts">
// Settings > General > Computer (docs/specs/computer-limits.md): how much of
// this computer agents may use, all projects together. A level sets every
// number; a number of the person's own shows the level as Custom. Below,
// the simulators agents keep to reuse, with Clean. On battery, fewer
// agents may start and builds may wait (opt-in).
import { bytes } from "../agents/resources";
import { announce } from "../kit/announce.svelte";
import type { AgentLimit, Computer, SetLimits } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";
import { computerState } from "./computer.svelte";

const { transport } = useOvra();
const computer = computerState(transport);
const limits = $derived(computer.limits);
let error = $state<string | null>(null);

const LEVELS: [Computer, string][] = [
  ["light", "Light"],
  ["balanced", "Balanced"],
  ["most", "Most"],
];
const IDLE = [0, 2, 5, 15, 30, 60];
/** Agents at once on battery when the person turns the limit on. */
const BATTERY_DEFAULT = 2;

async function change(set: SetLimits): Promise<void> {
  error = null;
  try {
    await computer.set(set);
  } catch (err) {
    error = err instanceof CoreError ? err.error.message : String(err);
  }
}

function number(
  input: HTMLInputElement,
  limit: AgentLimit,
  key: "agents" | "builds" | "devices" | "battery_agents",
): void {
  const value = Number(input.value);
  if (!Number.isInteger(value) || value < limit.min || value > limit.max) {
    error = `Choose a whole number from ${limit.min} to ${limit.max}.`;
    input.value = String(limit.limit);
    return;
  }
  void change({ [key]: value });
}

async function clean(device: string, name: string): Promise<void> {
  try {
    await computer.clean(device);
    announce(`Cleaned ${name}.`);
  } catch (err) {
    announce(err instanceof CoreError ? `${name}: ${err.error.message}` : `Could not clean ${name}.`);
  }
}

function idleLabel(min: number): string {
  return min === 0 ? "Never" : `After ${min} min`;
}
</script>

{#if limits}
  <section aria-labelledby="computer-limits" class="group" data-testid="computer-pane">
    <h3 id="computer-limits">All projects together</h3>
    <div class="box">
      <div class="xrow">
        <span class="text"><span id="computer-level">Level</span></span>
        <div class="seg" role="radiogroup" aria-labelledby="computer-level">
          {#each LEVELS as [level, label] (level)}
            <button
              type="button"
              role="radio"
              class="btn sm"
              aria-checked={!limits.custom && limits.level === level}
              onclick={() => void change({ level })}>{label}</button
            >
          {/each}
          {#if limits.custom}<span class="btn sm on" aria-current="true">Custom</span>{/if}
        </div>
      </div>
      {#each [["agents", "Agents at once", limits.agents], ["builds", "Builds at once", limits.builds], ["devices", "Simulators at once", limits.devices]] as const as [key, label, limit] (key)}
        <div class="xrow" data-testid={`computer-${key}`}>
          <span class="text"><label for={`computer-${key}-field`}>{label}</label></span>
          <input
            id={`computer-${key}-field`}
            type="number"
            min={limit.min}
            max={limit.max}
            step="1"
            value={limit.limit}
            onchange={(e) => number(e.currentTarget, limit, key)}
          />
        </div>
      {/each}
      <label class="xrow">
        <span class="text"
          ><span>Wait when memory is short</span><span class="hint">New agents, builds and simulators wait until memory is back.</span></span
        >
        <input type="checkbox" checked={limits.memory_guard} onchange={(e) => void change({ memory_guard: e.currentTarget.checked })} />
      </label>
      <label class="xrow">
        <span class="text"><span>Fewer agents on battery</span></span>
        <input
          type="checkbox"
          data-testid="computer-battery"
          checked={limits.battery_agents !== undefined}
          onchange={(e) => void change({ battery_agents: e.currentTarget.checked ? BATTERY_DEFAULT : 0 })}
        />
      </label>
      {#if limits.battery_agents !== undefined}
        <div class="xrow">
          <span class="text"><label for="computer-battery-agents">Agents at once on battery</label></span>
          <input
            id="computer-battery-agents"
            type="number"
            min={limits.agents.min}
            max={limits.agents.max}
            step="1"
            value={limits.battery_agents}
            onchange={(e) => number(e.currentTarget, { ...limits.agents, limit: limits.battery_agents ?? BATTERY_DEFAULT }, "battery_agents")}
          />
        </div>
        <label class="xrow">
          <span class="text"><span>Builds wait on battery</span></span>
          <input
            type="checkbox"
            checked={limits.battery_builds_wait}
            onchange={(e) => void change({ battery_builds_wait: e.currentTarget.checked })}
          />
        </label>
      {/if}
      <div class="xrow">
        <span class="text"><label for="computer-idle">Turn off idle simulators agents started</label></span>
        <select id="computer-idle" value={limits.idle_off_min} onchange={(e) => void change({ idle_off_min: Number(e.currentTarget.value) })}>
          {#each [...new Set([...IDLE, limits.idle_off_min])].sort((a, b) => a - b) as min (min)}
            <option value={min}>{idleLabel(min)}</option>
          {/each}
        </select>
      </div>
      {#if error}<p class="error" role="alert">{error}</p>{/if}
    </div>
  </section>
  <section aria-labelledby="computer-sims" class="group">
    <h3 id="computer-sims">Simulators agents reuse</h3>
    <div class="box">
      <label class="xrow">
        <span class="text"
          ><span>Agents reuse these and never delete one</span><span class="hint"
            >Leave off when the project keeps simulators of its own.</span
          ></span
        >
        <input type="checkbox" checked={limits.steer_sims} onchange={(e) => void change({ steer_sims: e.currentTarget.checked })} />
      </label>
      <label class="xrow">
        <span class="text"
          ><span>Clean grown simulators by themselves</span><span class="hint"
            >Over 10 GB, or unused for 30 days. Cleaning signs you out of apps on it.</span
          ></span
        >
        <input type="checkbox" checked={limits.auto_clean} onchange={(e) => void change({ auto_clean: e.currentTarget.checked })} />
      </label>
      {#each computer.devices as device (device.device)}
        {@const busy = computer.cleaning.includes(device.device)}
        <div class="xrow" data-testid="pool-device">
          <span class="text"
            ><span>{device.name}</span>{#if device.bytes !== undefined}<span class="hint">{bytes(device.bytes)}</span>{/if}</span
          >
          <button
            type="button"
            class="btn sm"
            disabled={busy}
            aria-busy={busy}
            title="Erases it: apps, data and sign-ins go, as on a new one"
            onclick={() => void clean(device.device, device.name)}>{busy ? "Cleaning…" : "Clean"}</button
          >
        </div>
      {:else}
        <p class="note">None yet.</p>
      {/each}
    </div>
  </section>
{/if}

<style>
  .group + .group {
    margin-top: var(--sp-5);
  }
  h3 {
    margin: 0 0 var(--sp-2);
    font: var(--t-small);
    font-weight: 600;
    color: var(--text-2);
  }
  .seg {
    display: flex;
    gap: var(--sp-1);
  }
  .seg [aria-checked="true"],
  .seg .on {
    background: var(--s3);
  }
  /* A field as in the other panes: a grey capsule, no browser border. */
  input[type="number"] {
    box-sizing: border-box;
    width: 72px;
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
    input[type="number"] {
      border: 1px solid ButtonText;
    }
  }
  .error {
    margin: 0;
    color: var(--danger);
    font: var(--t-small);
  }
  .note {
    margin: 0;
    padding: var(--sp-2) var(--sp-3);
    color: var(--text-2);
    font: var(--t-small);
  }
</style>
