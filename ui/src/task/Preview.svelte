<script lang="ts">
// The task sheet's Preview tab (docs/specs/redesign-board.md, T6): the dev
// servers that run for the task, each one press from its page, and the
// pages of the task's browser as tabs over the page itself. The sheet shows
// the tab only while there is something to show (tabs.ts).

import { untrack } from "svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import PageView from "../browser/PageView.svelte";
import type { PageId, SessionInfo } from "../lib/protocol";
import type { ServerInfo } from "../lib/protocol/servers";
import { useOvra } from "../shell/context";
import HostFrame from "./HostFrame.svelte";
import { previewWish, takeWish } from "./preview-wish.svelte";
import { PublicLinks } from "./public-links.svelte";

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

const { transport } = useOvra();
const browsers = sessionBrowsers(transport);
// svelte-ignore state_referenced_locally
const links = new PublicLinks(transport, session.project);
$effect(() => links.follow(transport));
let chosen = $state<PageId | null>(null);
/** The server shown in a frame: one that runs on the host, without a sandbox (`host_url`). */
let framed = $state<string | null>(null);
let error = $state<string | null>(null);

const pages = $derived(browsers.of(session.id));
const page = $derived(pages.find((p) => p.id === chosen) ?? pages[0] ?? null);
const frame = $derived(servers.find((s) => s.id === framed && s.host_url && s.status.state === "ready") ?? null);

// The server asked for ("Open preview", or the agent's own ask), else the first ready one once, so opening
// Preview shows the page without another press.
let shownFirst = false;
$effect(() => {
  void previewWish.session;
  const ready = servers.filter((s) => s.status.state === "ready");
  const first = ready[0];
  if (!first) return;
  untrack(() => {
    const wish = takeWish(session.id);
    const wanted = wish === undefined ? undefined : (ready.find((s) => s.id === wish) ?? first);
    if (wanted) void show(wanted);
    else if (!shownFirst && pages.length === 0 && !frame) void show(first);
    shownFirst = true;
  });
});

async function show(server: ServerInfo): Promise<void> {
  error = null;
  framed = server.host_url ? server.id : null;
  if (framed) return;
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
          {#if links.of(server.id)}
            {@const link = links.of(server.id)}
            <span class="public" title="Anyone with the link can reach this server">Public: {link?.url}</span>
            <button type="button" class="btn quiet sm" onclick={() => link && void links.stop(link)}>Stop</button>
          {/if}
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
          aria-selected={!frame && p.id === page?.id}
          title={p.url}
          onclick={() => {
            chosen = p.id;
            framed = null;
          }}>{p.title || p.url}</button
        >
      {/each}
    </div>
  {/if}
  {#if error ?? links.error}<p class="error" role="alert">{error ?? links.error}</p>{/if}
  {#if frame?.host_url}
    {#key frame.id}<HostFrame server={frame} url={frame.host_url} />{/key}
  {:else if page}
    {#key page.id}<PageView {page} />{/key}
  {:else if servers.length > 0}
    <p class="line">No page open yet. Show opens a server's page here.</p>
  {:else}
    <div class="none" data-testid="preview-none">
      {#if onsetup}<button type="button" class="btn primary" onclick={onsetup}>Set up a dev server</button>
      {:else}<h3>No dev server yet</h3>{/if}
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
  .public {
    user-select: text;
    overflow-wrap: anywhere;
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
