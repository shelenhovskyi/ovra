<script lang="ts">
// What takes the whole window instead of the board (docs/specs/redesign-board.md,
// S4): no project open yet, the connection to the core lost, or a page left
// from an earlier run of Ovra. A line and one way on each.
import FirstRun from "../start/FirstRun.svelte";

let {
  kind,
  wasOpen = false,
  reload = () => location.reload(),
}: {
  kind: "start" | "lost" | "refused";
  /** The connection worked before it was lost. */
  wasOpen?: boolean;
  reload?: () => void;
} = $props();
</script>

{#if kind === "start"}
  <!-- FirstRun holds the main landmark, so this frame is no landmark of its own. -->
  <div class="state start" data-testid="window-start"><FirstRun /></div>
{:else}
  <section class="state" role="alert" aria-labelledby="window-state-line" data-testid="window-{kind}">
    {#if kind === "lost"}
      <p id="window-state-line">
        {wasOpen ? "Ovra lost the connection to its core and keeps trying." : "Ovra cannot reach its core yet and keeps trying."}
      </p>
      <button type="button" class="btn" onclick={reload}>Reload the window</button>
    {:else}
      <p id="window-state-line">
        Ovra was restarted: open the new address it printed on the line that starts with <code>OVRA_URL=</code>.
      </p>
      <button type="button" class="btn" onclick={reload}>Try this address again</button>
    {/if}
  </section>
{/if}

<style>
  .state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--gap-group);
    height: 100%;
    min-height: 0;
    padding: var(--pad-dialog);
    text-align: center;
  }
  .state p {
    max-width: 60ch;
    margin: 0;
  }
  /* The first run fills the window: centred, its own ground stood as an empty island down to the edge. */
  .start {
    align-items: stretch;
    justify-content: flex-start;
    padding: 0;
    overflow: auto;
    text-align: start;
  }
</style>
