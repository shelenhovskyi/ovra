<script lang="ts">
// One line at start when Ovra's last run quit unexpectedly (Copy report),
// or when this run is a safe start after two crashes while opening
// (`docs/guide/window.md`, "If Ovra quit unexpectedly"). Closing it keeps
// it closed for this run.
import type { CrashState } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import Icon from "./Icon.svelte";

let { transport }: { transport: Pick<Transport, "call"> } = $props();

let crash = $state<CrashState | null>(null);
let copied = $state(false);

$effect(() => {
  let live = true;
  transport.call({ method: "info.crash" }).then(
    ({ data }) => {
      if (live) crash = data;
    },
    () => {},
  );
  return () => {
    live = false;
  };
});

const shown = $derived(crash !== null && (crash.report !== undefined || crash.safe_start));

async function copy(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    copied = true;
  } catch {
    // No clipboard (no focus or permission): the button stays as it was.
  }
}

function close(): void {
  crash = null;
  transport.call({ method: "info.dismiss_crash" }).catch(() => {});
}
</script>

{#if shown && crash}
  <div class="line" role="status" data-testid="crash-line">
    <p>
      {crash.safe_start
        ? "Ovra quit twice while opening, so this time it opened without extensions and tabs."
        : "Ovra quit unexpectedly."}
    </p>
    {#if crash.report}
      {@const text = crash.report.text}
      <button type="button" class="btn sm" onclick={() => copy(text)} data-testid="crash-copy"
        >{copied ? "Copied" : "Copy report"}</button
      >
    {/if}
    <button type="button" class="btn quiet icon sm" aria-label="Close" title="Close" onclick={close}
      ><Icon name="close" small /></button
    >
  </div>
{/if}

<style>
  .line {
    position: fixed;
    top: calc(var(--title-h, 40px) + var(--sp-2));
    left: 50%;
    z-index: 20;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
    box-sizing: border-box;
    max-width: min(640px, calc(100vw - 2 * var(--sp-4)));
    padding: var(--sp-2) var(--sp-2) var(--sp-2) var(--sp-3);
    color: var(--text);
    background: var(--s4);
    border-radius: var(--r-md);
    box-shadow: var(--card-shadow);
  }
  p {
    flex: 1;
    margin: 0;
  }
</style>
