<script lang="ts">
// The frame of a small view in a sheet (the audit log, Skills and
// instructions): the sheet has the title and Escape; the frame keeps what
// the view puts beside its title, above the content, which scrolls on its own.
import type { Snippet } from "svelte";

let { testid, tools, children }: { testid?: string; tools?: Snippet; children: Snippet } = $props();
</script>

<div class="view-frame" data-testid={testid}>
  {#if tools}<div class="sheet-tools">{@render tools()}</div>{/if}
  <div class="content">{@render children()}</div>
</div>

<style>
  /* The sheet draws the surface. */
  .view-frame {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .sheet-tools {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--gap-ctl);
    justify-content: flex-end;
    padding: 0 var(--pad-panel) var(--sp-2);
  }
  .content {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    overflow: auto;
  }
</style>
