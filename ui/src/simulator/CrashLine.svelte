<script lang="ts">
// A red line under the simulator when an app on it crashes while the tab
// shows (docs/specs/simulator.md): what crashed and "Ask the agent to fix",
// which puts a line in the Coordinator's field for the person to send.
// Crashes from before the tab opened are not shown.
import { handOff } from "../home/hand-off.svelte";
import type { DeviceId, SimCrash } from "../lib/protocol/simulator";
import { useOvra } from "../shell/context";

/** How often the reports are read while the tab shows. */
const EVERY_MS = 3000;
/** How far back each read looks, in seconds. */
const WINDOW = 600;

let { device, name }: { device: DeviceId; name: string } = $props();

const { transport } = useOvra();
let crash = $state<SimCrash | null>(null);

$effect(() => {
  const id = device;
  crash = null;
  /** Reports already there, or dismissed: never shown again. */
  let seen: Set<string> | null = null;
  let live = true;
  /** A read still waiting: the next is skipped, so slow reads never pile up. */
  let reading = false;
  const read = () => {
    if (reading || document.visibilityState !== "visible") return;
    reading = true;
    transport
      .call({ method: "simulator.crashes", params: { device: id, seconds: WINDOW } })
      .then(({ data }) => {
        if (!live) return;
        const ids = data.crashes.map((c) => c.id);
        if (seen === null) {
          seen = new Set(ids);
          return;
        }
        const fresh = data.crashes.find((c) => !seen?.has(c.id));
        if (fresh) {
          seen.add(fresh.id);
          crash = fresh;
        }
      })
      .catch(() => {
        // Not running any more, or an older core: nothing to show.
      })
      .finally(() => {
        reading = false;
      });
  };
  read();
  const timer = setInterval(read, EVERY_MS);
  return () => {
    live = false;
    clearInterval(timer);
  };
});

function ask(found: SimCrash): void {
  handOff({
    // Not the app's own name: report text reaches the Coordinator only through simulator_crashes, as data.
    text: `An app crashed on the ${name} simulator (${found.exception}). Read the report with simulator_crashes and fix it.`,
    how: "coordinator",
  });
  crash = null;
}
</script>

{#if crash}
  <p class="crash" role="alert" data-testid="simulator-crash">
    <span class="what" title={[crash.reason, ...crash.frames].filter(Boolean).join("\n")}
      >{crash.app} crashed: {crash.exception}</span
    >
    <button type="button" class="btn sm" onclick={() => crash && ask(crash)}>Ask the agent to fix</button>
    <button type="button" class="btn quiet sm" aria-label="Dismiss" onclick={() => (crash = null)}>×</button>
  </p>
{/if}

<style>
  .crash {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
    margin: 0;
    font: var(--t-small);
    color: var(--danger);
  }
  .what {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
