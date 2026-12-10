<script lang="ts">
// A PDF an agent made (a report, a document), drawn page by page by
// PDF.js into canvases: the desktop app's web view does not draw a PDF in a
// frame (on macOS it stays white), and canvases need no frame-src at all.
// A file PDF.js cannot read becomes a line with the file's own app, one press.
import { pdfPages } from "./pdf";

let { base64, path, onopen }: { base64: string; path: string; onopen?: () => void } = $props();

const name = $derived(path.slice(path.lastIndexOf("/") + 1));
let box = $state<HTMLDivElement | null>(null);
let failed = $state(false);

$effect(() => {
  const host = box;
  if (!host) return;
  failed = false;
  const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
  const width = host.clientWidth || 768;
  let live = true;
  const drawn = pdfPages(bytes, width, window.devicePixelRatio || 1, (canvas) => host.append(canvas));
  drawn.done.catch(() => {
    // A drawing stopped for a newer file rejects too; only this one's own failure counts.
    if (live) failed = true;
  });
  return () => {
    live = false;
    drawn.stop();
    host.replaceChildren();
  };
});
</script>

{#if failed}
  <p class="note" data-testid="pdf-fallback">
    {name} cannot be shown here.
    {#if onopen}<button class="btn sm" type="button" onclick={onopen}>Open in default app</button>{/if}
  </p>
{/if}
<div class="pdf" class:gone={failed} data-testid="pdf-view" role="document" aria-label={name} bind:this={box}></div>

<style>
  .pdf {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    width: 100%;
    height: 100%;
    overflow: auto;
    background: var(--s1);
  }
  .pdf.gone {
    display: none;
  }
  .pdf :global(canvas) {
    display: block;
    width: 100%;
    height: auto;
    background: white;
  }
  .note {
    margin: 0;
    padding: var(--sp-3);
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
</style>
