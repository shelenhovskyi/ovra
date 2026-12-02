<script lang="ts">
// The task sheet's Preview tab (docs/specs/redesign-board.md, T6): the dev
// servers that run for the task, each one press from its page, and the
// pages of the task's browser as tabs over the page itself. The sheet shows
// the tab only while there is something to show (tabs.ts).

import { sessionBrowsers } from "../browser/browser.svelte";
import PageView from "../browser/PageView.svelte";
import type { PageId, SessionInfo } from "../lib/protocol";
import type { ServerInfo } from "../lib/protocol/servers";
import { useOvra } from "../shell/context";

let {
  session,
  servers,
  onsetup,
}: {
  session: SessionInfo;
  servers: ServerInfo[];
  /** Goes where the project's dev servers are set up; without it, no button. */
  onsetup?: () => void;
} = $props();

const browsers = sessionBrowsers(useOvra().transport);
let chosen = $state<PageId | null>(null);
let error = $state<string | null>(null);

const pages = $derived(browsers.of(session.id));
const page = $derived(pages.find((p) => p.id === chosen) ?? pages[0] ?? null);

async function show(server: ServerInfo): Promise<void> {
  error = null;
  const url = `http://localhost:${server.port}/`;
  try {
    const open = pages.find((p) => p.url.startsWith(url)) ?? (await browsers.open(session.id, url));
    if (open) chosen = open.id;
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
  }
}
</script>

<div class="preview" data-testid="task-preview">
  {#if servers.length > 0}
    <ul class="servers" aria-label="Servers">
      {#each servers as server (server.id)}
        <li>
          <span class="name">{server.name}</span>
          <span class="line">{server.status.state === "ready" ? `port ${server.port}` : "starting"}</span>
          <button type="button" class="btn quiet sm" disabled={server.status.state !== "ready"} onclick={() => void show(server)}
            >Show</button
          >
        </li>
      {/each}
    </ul>
  {/if}
  {#if pages.length > 1}
    <div class="pages" role="tablist" aria-label="Pages">
      {#each pages as p (p.id)}
        <button
          type="button"
          role="tab"
          class="btn quiet sm"
          aria-selected={p.id === page?.id}
          title={p.url}
          onclick={() => (chosen = p.id)}>{p.title || p.url}</button
        >
      {/each}
    </div>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if page}
    {#key page.id}<PageView {page} />{/key}
  {:else if servers.length > 0}
    <p class="line">No page open yet. Show opens a server's page here.</p>
  {:else}
    <div class="none" data-testid="preview-none">
      <h3>No dev server yet</h3>
      <p class="line">Add the command that starts your app. Then you and its agent see the app here.</p>
      {#if onsetup}<button type="button" class="btn primary" onclick={onsetup}>Set up a dev server</button>{/if}
    </div>
  {/if}
</div>

<style>
  .preview {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--sp-2);
    min-height: 0;
  }
  .servers {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .servers li {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-2);
  }
  .pages {
    display: flex;
    gap: var(--sp-1);
    overflow-x: auto;
  }
  .pages [aria-selected="true"] {
    background: var(--s2);
  }
  .none {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--sp-2);
  }
  h3 {
    margin: 0;
    font: var(--t-headline);
  }
  .line,
  .error {
    margin: 0;
    font: var(--t-small);
    color: var(--text-2);
  }
  .error {
    color: var(--danger);
  }
</style>
