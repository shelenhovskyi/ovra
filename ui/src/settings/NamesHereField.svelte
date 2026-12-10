<script lang="ts">
// Settings > Extras: the computer's own model names tasks
// (docs/specs/on-device.md). On by default, and shown only where the
// computer has a model of its own; the core keeps it.
import { untrack } from "svelte";
import type { OnDeviceState } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";

const { transport } = useOvra();
let now = $state<OnDeviceState | null>(null);
let error = $state<string | null>(null);

$effect(() =>
  untrack(() => {
    void transport.call({ method: "ondevice.get" }).then(
      ({ data }) => (now = data),
      () => undefined,
    );
  }),
);

async function set(on: boolean): Promise<void> {
  error = null;
  try {
    now = (await transport.call({ method: "ondevice.set_names", params: { on } })).data;
  } catch (err) {
    error = err instanceof CoreError ? err.error.message : String(err);
  }
}
</script>

{#if now?.model}
  <div class="xrow">
    <span class="text">
      <label for="names-here">Name tasks on this computer</label>
      <span class="hint" id="names-here-why">Free and offline. Claude names the ones it cannot.</span>
    </span>
    <input
      id="names-here"
      type="checkbox"
      role="switch"
      checked={now.names}
      onchange={(event) => void set(event.currentTarget.checked)}
      aria-describedby="names-here-why"
      data-testid="names-here"
    />
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </div>
{/if}

<style>
  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
