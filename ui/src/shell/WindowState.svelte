<script lang="ts">
// What takes the whole window instead of the board (docs/specs/redesign-board.md,
// S4): no project open yet, the connection to the core lost, or a page left
// from an earlier run of Ovra. A line and one way on each.
import type { Transport } from "../lib/transport";
import FolderBrowser from "../tree/FolderBrowser.svelte";
import { FolderOpener } from "../tree/folder-opener.svelte";
import ProjectList from "../tree/ProjectList.svelte";
import type { Workspace } from "./workspace.svelte";

let {
  kind,
  transport,
  workspace,
  wasOpen = false,
  reload = () => location.reload(),
}: {
  kind: "start" | "lost" | "refused";
  transport: Transport;
  workspace: Workspace;
  /** The connection worked before it was lost. */
  wasOpen?: boolean;
  reload?: () => void;
} = $props();

// svelte-ignore state_referenced_locally
const opener = new FolderOpener(transport, (opened) => {
  workspace.openPath = null;
  workspace.mode = "view";
  workspace.project = opened;
});
</script>

{#if kind === "start"}
  <!-- Track G replaces this with the first run (start/FirstRun.svelte). -->
  <section class="state start" aria-label="Projects" data-testid="window-start">
    <ProjectList {transport} {opener} />
    {#if opener.browsing}<FolderBrowser {transport} {opener} onclose={() => (opener.browsing = false)} />{/if}
  </section>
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
  .start {
    justify-content: flex-start;
    overflow: auto;
    text-align: start;
  }
</style>
