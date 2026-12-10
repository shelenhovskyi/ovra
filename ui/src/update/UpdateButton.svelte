<script lang="ts">
// The top bar's one update button (docs/specs/updates.md): Restart to
// update while a verified build waits, else What's new once after an
// update. Nothing at all otherwise, and never a failure: those are in
// Settings > About.
import { announce } from "../kit/announce.svelte";
import { inside } from "../kit/inside";
import Popover from "../kit/Popover.svelte";
import { useOvra } from "../shell/context";
import { renderMarkdown } from "../viewers/markdown";
import { updates } from "./update.svelte";

const { transport } = useOvra();
const store = updates(transport);
const ready = $derived(store.state?.ready);
const fresh = $derived(store.state?.whats_new);

let opened = $state(false);
let busy = $state(false);
let anchor = $state<HTMLDivElement>();

async function restart(): Promise<void> {
  busy = true;
  try {
    await store.restart();
  } catch (err) {
    announce(`Could not update: ${err instanceof Error ? err.message : String(err)}`);
  } finally {
    busy = false;
  }
}

function close(): void {
  opened = false;
  void store.seen();
}
</script>

<div class="anchor" bind:this={anchor}>
  {#if ready}
    <button
      type="button"
      class="btn quiet sm"
      data-testid="update-restart"
      title={store.state?.waiting ? `Ovra ${ready.version} installs once no agent works.` : `Ovra ${ready.version} is ready.`}
      disabled={busy || store.state?.waiting}
      onclick={() => void restart()}>{store.state?.waiting ? "Updates when agents finish" : "Restart to update"}</button
    >
  {:else if fresh}
    <button
      type="button"
      class="btn quiet sm"
      data-testid="update-whats-new"
      aria-expanded={opened}
      aria-haspopup="dialog"
      onclick={() => (opened ? close() : (opened = true))}>What's new in {fresh.version}</button
    >
    {#if opened}
      <div class="place" {@attach inside}>
        <Popover label="What's new in {fresh.version}" modal={false} around={anchor} onclose={close}>
          <!-- Safe: renderMarkdown escapes raw HTML and drops unsafe URLs. -->
          <div class="notes" data-testid="update-notes">{@html renderMarkdown(fresh.notes || "Small fixes.")}</div>
        </Popover>
      </div>
    {/if}
  {/if}
</div>

<style>
  .anchor {
    position: relative;
    display: flex;
    min-width: 0;
  }
  .place {
    position: absolute;
    z-index: 10;
    top: calc(100% + var(--sp-1));
    right: 0;
    width: calc(var(--sp-12) * 8);
    max-width: calc(100vw - 2 * var(--sp-4));
  }
  .notes {
    max-height: 60vh;
    padding: var(--sp-2) var(--sp-3);
    overflow: auto;
    font: var(--t-body);
    user-select: text;
  }
  .notes :global(:first-child) {
    margin-top: 0;
  }
  .notes :global(:last-child) {
    margin-bottom: 0;
  }
</style>
