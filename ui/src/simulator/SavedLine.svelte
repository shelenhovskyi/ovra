<script lang="ts">
// A quiet line under the simulator after Ovra copied an app's data before an
// agent's run (docs/specs/ui-guards.md): Restore puts that copy back and keeps
// what it replaces as a copy too, so the line then offers the way back.
// Only a recent copy shows; older ones wait in Ovra's data folder.
import type { DeviceId, SavedAppData } from "../lib/protocol/simulator";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";

/** How often the copies are read while the tab shows: a folder listing, cheap. */
const EVERY_MS = 5000;
/** A copy older than this is not offered here. */
const RECENT_MS = 12 * 60 * 60 * 1000;

let { device }: { device: DeviceId } = $props();

const { transport } = useOvra();
let newest = $state<SavedAppData | null>(null);
let dismissed = $state<string | null>(null);
let restoring = $state(false);
let error = $state<string | null>(null);

function read(id: DeviceId, live: () => boolean): void {
  if (document.visibilityState !== "visible") return;
  transport
    .call({ method: "simulator.saved", params: { device: id } })
    .then(({ data }) => {
      if (!live()) return;
      const first = data.copies[0] ?? null;
      newest = first && Date.now() - first.taken_ms < RECENT_MS ? first : null;
    })
    .catch(() => {
      // An older core, or no data folder: nothing to offer.
    });
}

$effect(() => {
  const id = device;
  newest = null;
  let live = true;
  read(id, () => live);
  const timer = setInterval(() => read(id, () => live), EVERY_MS);
  return () => {
    live = false;
    clearInterval(timer);
  };
});

const time = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

async function restore(copy: SavedAppData): Promise<void> {
  const id = device;
  restoring = true;
  error = null;
  try {
    await transport.call({ method: "simulator.restore", params: { device: id, bundle: copy.bundle, id: copy.id } });
    read(id, () => device === id);
  } catch (err) {
    error = err instanceof CoreError ? err.error.message : String(err);
  } finally {
    restoring = false;
  }
}
</script>

{#if newest && newest.id !== dismissed}
  {@const copy = newest}
  <p class="saved" data-testid="simulator-saved">
    <span
      class="what"
      title={copy.before_restore
        ? "What the app held before the last Restore"
        : "Ovra copied it before an agent's run, in case a step deleted something"}
      >{copy.bundle} data from {time(copy.taken_ms)}</span
    >
    <button
      type="button"
      class="btn quiet sm"
      title="Puts this copy back; what the app holds now is kept as a copy too"
      disabled={restoring}
      onclick={() => void restore(copy)}>{restoring ? "Restoring" : "Restore"}</button
    >
    <button type="button" class="btn quiet sm" aria-label="Dismiss" onclick={() => (dismissed = copy.id)}>×</button>
  </p>
{/if}
{#if error}<p class="error" role="alert">{error}</p>{/if}

<style>
  .saved {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
    margin: 0;
    font: var(--t-small);
    color: var(--text-2);
  }
  .what {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .error {
    margin: 0;
    font: var(--t-small);
    color: var(--danger);
  }
</style>
