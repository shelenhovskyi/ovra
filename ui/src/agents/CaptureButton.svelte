<script lang="ts">
// The camera beside "+" in a message box: a part of the screen the person
// picks goes in as an image chip (`ContextInput.capture`). Only where the
// desktop app has the system's tool for it.
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";

let { capture, disabled = false }: { capture: () => Promise<void>; disabled?: boolean } = $props();

const { transport } = useOvra();
let busy = $state(false);

async function take(): Promise<void> {
  busy = true;
  try {
    await capture();
  } finally {
    busy = false;
  }
}
</script>

{#if transport.captureScreen}
  <button
    type="button"
    class="btn quiet icon msg-plus"
    aria-label="Add a screenshot"
    title="Add a screenshot of a part of the screen"
    disabled={disabled || busy}
    data-testid="capture-screen"
    onclick={() => void take()}><Icon name="camera" /></button
  >
{/if}
