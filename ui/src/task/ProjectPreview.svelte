<script lang="ts">
// The project's Preview of one of its own web pages, opened with "Open in
// Preview" outside any task (`openInPreview` without a task): shown without a
// server (`servers.page`). Back returns to the project's servers.
import { type Snippet, untrack } from "svelte";
import type { ProjectId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import HostFrame from "./HostFrame.svelte";
import { PROJECT, pageWish, takePage } from "./preview-wish.svelte";

let { project, children }: { project: ProjectId; children: Snippet } = $props();

const { transport } = useOvra();
let page = $state<{ path: string; url: string; scripts: boolean } | null>(null);
let error = $state<string | null>(null);

$effect(() => {
  void pageWish.session;
  untrack(() => {
    const asked = takePage(PROJECT);
    if (asked) void show(asked.path);
  });
});

async function show(path: string): Promise<void> {
  error = null;
  try {
    const answer = await transport.call({ method: "servers.page", params: { project, work_dir: null, path } });
    page = { path, ...answer.data };
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
  }
}
</script>

{#if error}<p class="error" role="alert">{error}</p>{/if}
{#if page}
  <div class="page" data-testid="project-page">
    <button type="button" class="btn quiet sm" onclick={() => (page = null)}>Back</button>
    {#key page.url}<HostFrame name={page.path} url={page.url} scripts={page.scripts} />{/key}
  </div>
{:else}
  {@render children()}
{/if}

<style>
  .page {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--sp-2);
    min-height: 0;
  }
  .page :global(.host) {
    align-self: stretch;
  }
  .error {
    margin: 0;
    color: var(--danger);
    font: var(--t-small);
  }
</style>
